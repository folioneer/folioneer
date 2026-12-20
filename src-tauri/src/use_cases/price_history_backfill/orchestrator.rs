//! Orchestrates the price history backfill of one holding (MKT-190–199): resolves
//! the held period from the account's transactions, fetches the provider's daily
//! closes in consecutive windows, and hands them to the asset service, which
//! records them on the dates that carry no price.

use crate::shared::domain::iso_date::iso_text;
use std::sync::Arc;

use chrono::{Duration, NaiveDate};

use crate::context::account::{AccountError, AccountServiceContract};
use crate::context::asset::{
    derive_yahoo_symbol_with_exchange, AssetError, AssetServiceContract, DatedClose,
    PriceHistoryBackfillOutcome, PriceProvider,
};
use crate::core::cash::is_cash_asset;
use crate::core::logger::BACKEND;

use super::error::{PriceHistoryBackfillError, PriceHistoryBackfillTask};

/// Longest window requested at once (MKT-193).
const WINDOW_DAYS: i64 = 365;

/// Supplies today's local date; injected so the held period's end is testable.
pub type Today = Arc<dyn Fn() -> NaiveDate + Send + Sync>;

/// Orchestrates the price history backfill behind the holding-row action.
pub struct PriceHistoryBackfillUseCase {
    account_service: Arc<dyn AccountServiceContract>,
    asset_service: Arc<dyn AssetServiceContract>,
    price_provider: Arc<dyn PriceProvider>,
    today: Today,
}

impl PriceHistoryBackfillUseCase {
    /// Creates a new use case.
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        asset_service: Arc<dyn AssetServiceContract>,
        price_provider: Arc<dyn PriceProvider>,
        today: Today,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            price_provider,
            today,
        }
    }

    /// Fills the price history of `asset_id` in `account_id` over the held period
    /// (MKT-191) on the dates that carry no price (MKT-192). Every window is fetched
    /// before anything is recorded (MKT-195).
    pub async fn backfill(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<PriceHistoryBackfillOutcome, PriceHistoryBackfillError> {
        self.account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;
        if is_cash_asset(asset_id) {
            return Err(AssetError::CashAssetNotEditable.into());
        }
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await?
            .ok_or_else(|| AssetError::AssetNotFound {
                id: asset_id.to_string(),
            })?;
        if asset.is_archived {
            return Err(AssetError::Archived.into());
        }
        if asset.price_refresh_blocked {
            return Err(PriceHistoryBackfillTask::PriceRefreshBlocked.into());
        }

        let Some((from, to)) = self.held_period(account_id, asset_id).await? else {
            return Ok(PriceHistoryBackfillOutcome {
                written: 0,
                already_priced: 0,
            });
        };
        let symbol = derive_yahoo_symbol_with_exchange(&asset.reference, asset.exchange.as_ref())
            .ok_or(PriceHistoryBackfillTask::TickerNotResolved)?;
        let closes = self.fetch_closes(&symbol, from, to).await?;
        // MKT-196 — a period of a week or more always holds a trading day, so a known
        // symbol without any close there has no history with the provider.
        const TRADING_WEEK_DAYS: i64 = 7;
        if closes.is_empty() && (to - from).num_days() + 1 >= TRADING_WEEK_DAYS {
            return Err(PriceHistoryBackfillTask::TickerNotResolved.into());
        }

        // MKT-230 — the splits the provider reports from the held period's start, read
        // before anything is kept, a period with no close included: a failed reading
        // rejects the backfill as a failed close request does (MKT-193B, MKT-195).
        let from = from.to_string();
        let splits = self
            .price_provider
            .fetch_splits(&symbol, &from)
            .await
            .map_err(|error| {
                tracing::warn!(target: BACKEND, symbol = %symbol, from = %from, err = ?error, "price history backfill: split request failed");
                PriceHistoryBackfillTask::ProviderUnreachable
            })?;
        self.asset_service
            .record_reported_splits(asset_id, &from, &splits)
            .await?;
        if closes.is_empty() {
            return Ok(PriceHistoryBackfillOutcome {
                written: 0,
                already_priced: 0,
            });
        }
        Ok(self
            .asset_service
            .record_missing_daily_closes(asset_id, closes)
            .await?)
    }

    /// The held period (MKT-191): from the account's earliest transaction on the
    /// asset through yesterday while the holding is active, otherwise through its
    /// latest transaction — never past yesterday, since today's price belongs to the
    /// fetch tasks. `None` when the period would start after yesterday (a holding
    /// opened today), or when today has no previous date.
    async fn held_period(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<(NaiveDate, NaiveDate)>, PriceHistoryBackfillError> {
        let transactions = self
            .account_service
            .get_all_transactions_for_account(account_id)
            .await?;
        let mut dates = transactions
            .iter()
            .filter(|transaction| transaction.asset_id == asset_id)
            .filter_map(|transaction| {
                NaiveDate::parse_from_str(&iso_text(transaction.date), "%Y-%m-%d").ok()
            });
        let first = dates
            .next()
            .ok_or(PriceHistoryBackfillTask::AssetNeverHeld)?;
        let (earliest, latest) = dates.fold((first, first), |(earliest, latest), date| {
            (earliest.min(date), latest.max(date))
        });

        let active = self
            .account_service
            .get_holding_by_account_asset(account_id, asset_id)
            .await?
            .is_some_and(|holding| holding.is_active());
        let Some(yesterday) = (self.today)().pred_opt() else {
            return Ok(None);
        };
        let end = if active {
            yesterday
        } else {
            latest.min(yesterday)
        };
        Ok((earliest <= end).then_some((earliest, end)))
    }

    /// Requests the daily closes of `[from, to]` window by window (MKT-193) and
    /// returns them in date order, one per date inside the period. Any failed
    /// request rejects the whole backfill (MKT-195); a symbol the provider reports
    /// unknown rejects it as an unresolvable ticker (MKT-196).
    async fn fetch_closes(
        &self,
        symbol: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<DatedClose>, PriceHistoryBackfillError> {
        let mut closes: Vec<DatedClose> = Vec::new();
        for (window_from, window_to) in held_period_windows(from, to) {
            let served = self
                .price_provider
                .fetch_daily_closes(symbol, &window_from.to_string(), &window_to.to_string())
                .await
                .map_err(|error| {
                    tracing::warn!(target: BACKEND, symbol = %symbol, from = %window_from, to = %window_to, err = ?error, "price history backfill: daily-close request failed");
                    PriceHistoryBackfillTask::ProviderUnreachable
                })?;
            // MKT-196 — an unknown symbol is unknown for every window: stop here.
            let Some(served) = served else {
                return Err(PriceHistoryBackfillTask::TickerNotResolved.into());
            };
            closes.extend(served);
        }
        let (from, to) = (from.to_string(), to.to_string());
        closes.retain(|close| close.date >= from && close.date <= to);
        closes.sort_by(|left, right| left.date.cmp(&right.date));
        closes.dedup_by(|left, right| left.date == right.date);
        Ok(closes)
    }
}

/// Splits `[from, to]` into consecutive windows of at most [`WINDOW_DAYS`] days
/// (MKT-193).
fn held_period_windows(from: NaiveDate, to: NaiveDate) -> Vec<(NaiveDate, NaiveDate)> {
    let mut windows = Vec::new();
    let mut start = from;
    while start <= to {
        let end = (start + Duration::days(WINDOW_DAYS - 1)).min(to);
        windows.push((start, end));
        let Some(next) = end.succ_opt() else {
            break;
        };
        start = next;
    }
    windows
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
