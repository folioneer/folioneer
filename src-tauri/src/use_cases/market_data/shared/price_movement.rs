//! Price Movement report arithmetic (PMV spec) — pure, synchronous, no I/O, no
//! injected services. Consumes the "before" snapshot captured at refresh start
//! (`asset_price_fetch::movement_capture::PriceMovementCapture::capture`) plus
//! what the refresh itself wrote, and produces the `PriceMovementReport` event
//! payload. Never re-reads the database (PMV-026).

use crate::context::account::{Account, Holding};
use crate::context::asset::AssetPrice;
use crate::core::event_bus::{PriceMovementReport, PriceMovementRow};
use crate::shared::domain::iso_date::iso_text;
use crate::shared::domain::name::order_of;
use jiff::civil::Date;
use std::collections::{HashMap, HashSet};

use crate::use_cases::shared::global_value::{account_global_value, ValuationSnapshot};
use crate::use_cases::shared::valuation::convert_at_rate;

/// The "before" reading plus everything `build_report` needs to compute the
/// "after" reading without touching the database again (PMV-020/021/026).
pub struct PriceMovementBaseline {
    /// Every account the report reads (PMV-030), with a row or not.
    pub accounts: Vec<Account>,
    /// Each account's active holdings, keyed by `account_id`, as they stood at
    /// refresh start — the SAME holdings feed both readings (PMV-020).
    pub holdings_by_account: HashMap<String, Vec<Holding>>,
    /// Prices and rates frozen at refresh start (PMV-020/021). `build_report`
    /// overlays `fetched` on top of `snapshot.prices` — guarded — to produce
    /// the "after" reading; `snapshot.rates` is reused unchanged for both
    /// readings.
    pub snapshot: ValuationSnapshot,
    /// Each account's Global Value computed over `snapshot` before the fetch
    /// (PMV-021), keyed by `account_id`.
    pub before_by_account: HashMap<String, i64>,
    /// The observation date the portfolio carried before this fetch (PMV-050)
    /// — the max `AssetPrice.date` over the in-scope assets at refresh start;
    /// `None` when none carried a price (PMV-052).
    pub observed_from: Option<String>,
    /// Accounts with an active non-cash holding whose currency cannot be
    /// converted — to the holding's account currency, or the account's own
    /// currency to the reference currency (PMV-032 second condition, PMV-042).
    pub rate_missing_accounts: HashSet<String>,
    /// What brings each account into the totals, read with the baseline.
    pub reference: ReferenceRates,
}

/// The currency both totals are reported in (GPF-011), and the recorded rates into it: never a
/// purchase's (FXR-039).
pub struct ReferenceRates {
    /// The reference currency.
    pub currency: String,
    /// Rate micros by account currency; none where no rate is recorded.
    pub by_currency: HashMap<String, i64>,
}

/// PMV-011/022/030..052/060 — builds the Price Movement report from the
/// frozen `baseline`, the prices this refresh actually wrote (`fetched`,
/// keyed by `asset_id`), and the MKT-171 skip set (`unpriced_asset_ids`).
pub fn build_report(
    baseline: PriceMovementBaseline,
    fetched: &HashMap<String, AssetPrice>,
    unpriced_asset_ids: &HashSet<String>,
) -> PriceMovementReport {
    let PriceMovementBaseline {
        accounts,
        holdings_by_account,
        snapshot,
        before_by_account,
        observed_from,
        rate_missing_accounts,
        reference,
    } = baseline;

    // PMV-022 — the "after" prices are the ones THIS refresh left in place, not a
    // re-read (PMV-026). A fetched row only supersedes the baseline when it is at
    // least as recent: `get_latest` orders by date, so a past-dated write leaves
    // the previous price in force (ADR-012). An equal date IS applied — the upsert
    // replaced that very row (MKT-025).
    let mut after_prices = snapshot.prices.clone();
    let mut applied_dates: Vec<Date> = Vec::new();
    // PMV-030 / PFL-050 — the later date reads the assets the report's accounts still hold; a
    // refresh also prices other profiles' assets (MKT-122), whose dates are not this report's.
    let held: HashSet<&str> = holdings_by_account
        .values()
        .flatten()
        .filter(|holding| holding.is_active())
        .map(|holding| holding.asset_id.as_str())
        .collect();
    for (asset_id, fetched_price) in fetched {
        let supersedes = match snapshot.prices.get(asset_id) {
            None => true,
            Some(baseline_price) => fetched_price.date >= baseline_price.date,
        };
        if supersedes {
            if held.contains(asset_id.as_str()) {
                applied_dates.push(fetched_price.date);
            }
            after_prices.insert(asset_id.clone(), fetched_price.clone());
        }
    }
    let after_snapshot = ValuationSnapshot {
        assets: snapshot.assets,
        prices: after_prices,
        rates: snapshot.rates,
    };

    // PMV-033 — account name ascending, whatever order the user gives the accounts list.
    let mut accounts = accounts;
    accounts.sort_by_cached_key(|account| order_of(&account.name));

    let mut rows = Vec::with_capacity(accounts.len());
    let mut unchanged_accounts: u32 = 0;
    let mut total_before: i64 = 0;
    let mut total_after: i64 = 0;
    for account in accounts {
        let holdings = holdings_by_account
            .get(&account.id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let before = before_by_account.get(&account.id).copied().unwrap_or(0);
        let after = account_global_value(&account.currency, holdings, &after_snapshot);

        // PMV-032 — only a holding MEANT to be read at its current price counts: the
        // MKT-171 skip set leaves out system cash (MKT-116) and locked holdings (MKT-151)
        // and holds an asset with no ticker (MKT-114), so no further filtering is owed.
        let incomplete = rate_missing_accounts.contains(&account.id)
            || holdings
                .iter()
                .filter(|holding| holding.is_active())
                .any(|holding| unpriced_asset_ids.contains(&holding.asset_id));

        // PMV-040/042 — both totals in the reference currency; an account with no
        // usable rate contributes 0 to each (FXR-034/GPF) while keeping its own row.
        let to_reference = reference.by_currency.get(&account.currency).copied();
        if let Some(rate) = to_reference {
            total_before = total_before.saturating_add(convert_at_rate(before, rate));
            total_after = total_after.saturating_add(convert_at_rate(after, rate));
        }

        // PMV-030 — any difference is a movement, one too small to show included; an unmoved
        // account is listed only when its reading is incomplete.
        if before == after && !incomplete {
            unchanged_accounts = unchanged_accounts.saturating_add(1);
            continue;
        }
        rows.push(PriceMovementRow {
            account_id: account.id,
            name: account.name,
            currency: account.currency,
            before,
            after,
            movement_pct: movement_pct(before, after),
            movement_amount: movement_amount(before, after),
            incomplete,
        });
    }

    // PMV-051/052 — the later date is the most recent one this refresh actually
    // applied. It is carried whenever it advances the portfolio, including when
    // nothing was priced before; the two dates are otherwise independent.
    let observed_to = applied_dates
        .into_iter()
        .max()
        .map(iso_text)
        .filter(|applied| match observed_from.as_deref() {
            Some(from) => applied.as_str() > from,
            None => true,
        });

    let incomplete = rows.iter().any(|row| row.incomplete);
    PriceMovementReport {
        total_movement_pct: movement_pct(total_before, total_after),
        total_movement_amount: movement_amount(total_before, total_after),
        rows,
        total_before,
        total_after,
        total_currency: reference.currency,
        observed_from,
        observed_to,
        unchanged_accounts,
        incomplete,
    }
}

/// PMV-024/041 — movement as micro-percent of the earlier value. Absent when the
/// earlier value is not positive (PMV-025/044) or the two are equal (PMV-031/045).
fn movement_pct(before: i64, after: i64) -> Option<i64> {
    if before <= 0 || after == before {
        return None;
    }
    Some(((after as i128 - before as i128) * 100_000_000 / before as i128) as i64)
}

/// PMV-027/046 — movement as a signed amount in the currency of the two values. Absent
/// when they are equal (PMV-031/045); a non-positive earlier value still has one.
fn movement_amount(before: i64, after: i64) -> Option<i64> {
    (after != before).then(|| after.saturating_sub(before))
}

#[cfg(test)]
#[path = "price_movement_tests.rs"]
mod tests;
