//! One asset's position: its value, whether it is held, when it closed, and its performance
//! over a span (PRF-082, PRF-083, PRF-085).

use super::*;

/// ACD-056/057 / PRF-083 — Simple Dietz position performance for ONE asset over
/// the window `[period_start, period_end]`: net-of-flows gain plus micro-percent.
/// Unlike the account-level `metric_for_span`, the external flows of a position
/// are its own Purchase (`+total_amount`), Sell (`−total_amount`) and
/// OpeningBalance (`+total_amount`) transactions — Deposit/Withdrawal move the
/// account's cash, not the position — and dividends received inside the window
/// are added to the gain (DIV-071 semantics):
/// `gain = end_value − start_value − net_flow + dividends`.
///
/// `asset_transactions` must be pre-filtered to the asset being measured.
/// `pct` is the gain over the average invested, the days it was dust left out
/// (PRF-083A, PRF-083B); `None` when that average is not positive.
pub(crate) fn holding_performance_for_span(
    asset_transactions: &[&Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> PerformanceMetric {
    let flows = position_flows(asset_transactions);
    holding_performance_for_span_over_flows(
        &days_of(asset_transactions, priced_assets),
        &flows.trades,
        &flows.dividends,
        start_value,
        end_value,
        period_start,
        period_end,
    )
}

/// The position of one account's transactions of one asset, day by day.
fn days_of<'a>(
    asset_transactions: &[&Transaction],
    priced_assets: &'a HashMap<String, PricedAsset>,
) -> PositionDays<'a> {
    let priced = asset_transactions
        .first()
        .and_then(|transaction| priced_assets.get(&transaction.asset_id));
    PositionDays::read(asset_transactions, priced, Transfers::MoveUnits)
}

/// PRF-083 over pre-extracted position flows: the position Simple Dietz for a
/// span whose trade flows and dividends are already signed dated amounts in the
/// reporting currency (`position_flows`, or currency-converted flows in a
/// cross-account aggregation, GPF-030). Flows dated outside
/// `[period_start, period_end]` are ignored; dividends within the window are
/// added to the gain: `gain = end_value − start_value − net_flow + dividends`.
/// `position` tells which days count in the average invested (PRF-083A); `pct` is
/// `None` when that average is not positive.
pub(crate) fn holding_performance_for_span_over_flows(
    position: &PositionDays,
    trades: &[DatedFlow],
    dividends: &[DatedFlow],
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> PerformanceMetric {
    let net_flow: i128 = trades
        .iter()
        .filter(|flow| flow.date >= period_start && flow.date <= period_end)
        .map(|flow| flow.amount as i128)
        .sum();
    let dividends_in_window: i128 = dividends
        .iter()
        .filter(|flow| flow.date >= period_start && flow.date <= period_end)
        .map(|flow| flow.amount as i128)
        .sum();

    let gain = end_value as i128 - start_value as i128 - net_flow + dividends_in_window;
    debug_assert!(
        gain <= i64::MAX as i128 && gain >= i64::MIN as i128,
        "holding_performance_for_span_over_flows gain i64 overflow: {gain}"
    );
    let pct = position
        .invested(trades, start_value, period_start, period_end)
        .map(|invested| (gain * PERCENT_SCALE * invested.days / invested.total) as i64);
    PerformanceMetric {
        gain: gain as i64,
        pct,
    }
}

/// PRF-086 — the **windowed** variant of `holding_performance_for_span`:
/// identical except that `OpeningBalance` flows carry their entry-date market
/// value. Used by every calendar-window position metric; lifetime metrics keep
/// `holding_performance_for_span`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn holding_performance_for_span_windowed(
    asset_transactions: &[&Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> PerformanceMetric {
    let flows = position_flows_windowed(
        asset_transactions,
        priced_assets,
        rate_map,
        account_currency,
    );
    holding_performance_for_span_over_flows(
        &days_of(asset_transactions, priced_assets),
        &flows.trades,
        &flows.dividends,
        start_value,
        end_value,
        period_start,
        period_end,
    )
}

/// ACD-056/057 — the percentage of `holding_performance_for_span_windowed`
/// (per-line window returns are calendar-window metrics per PRF-086), for
/// callers that only consume the micro-percent.
#[allow(clippy::too_many_arguments)]
pub(crate) fn holding_metric_for_span(
    asset_transactions: &[&Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> Option<i64> {
    holding_performance_for_span_windowed(
        asset_transactions,
        priced_assets,
        rate_map,
        account_currency,
        start_value,
        end_value,
        period_start,
        period_end,
    )
    .pct
}

/// ACD-057, PRF-083 — whether the position holds a positive quantity at the end of
/// `as_of`, from the asset's transaction replay (PRF-021).
pub(crate) fn position_held_as_of(
    asset_transactions: &[Transaction],
    asset_id: &str,
    as_of: NaiveDate,
) -> bool {
    Account::quantity_held_as_of(asset_transactions, asset_id, from_chrono(as_of)) > 0
}

/// PRF-022 / PRF-022A — what one unit of a holding is worth in the account's currency as
/// of `date`: the asset's carry-forward recorded price, converted at `rate` when the asset
/// is in another currency; where no price is recorded on or before `date`, or no usable rate
/// converts it (FXR-034), the holding's average cost on that date, under the account's
/// `method`. None when nothing is held then.
pub(crate) fn unit_value_as_of(
    priced: &PricedAsset,
    transactions: &[Transaction],
    asset_id: &str,
    account_currency: &str,
    method: CostBasisMethod,
    rate: Option<i64>,
    date: NaiveDate,
) -> Option<i128> {
    let price = priced.price_as_of(date).map(|price| price as i128);
    let converted = if priced.currency == account_currency {
        price
    } else {
        price.zip(rate).map(|(price, rate)| at_rate(price, rate))
    };
    if converted.is_some() {
        return converted;
    }
    let held =
        Account::reconstruct_holding_as_of(transactions, asset_id, from_chrono(date), method);
    (held.quantity > 0).then_some(held.average_price as i128)
}

/// PRF-082 — market value of ONE asset's position as of `period_end`, in
/// account-currency micros: the quantity reconstructed from the asset's
/// transaction replay (PRF-021) valued at the carry-forward price (PRF-022) and
/// the FX rate at `period_end` (FXR-042), or at its cost with no recorded price
/// (PRF-022A) or no usable rate as of the date (FXR-034). Contributes 0 when the position
/// is not held, or when the scoped asset is the Cash class — mirroring the priced-holding path of `end_value_as_of`, which never values the cash
/// line as a holding.
pub(crate) fn holding_end_value_as_of(
    asset_transactions: &[Transaction],
    asset_id: &str,
    priced_assets: &HashMap<String, PricedAsset>,
    rate_map: &RateMap,
    account_currency: &str,
    method: CostBasisMethod,
    period_end: NaiveDate,
) -> i64 {
    let quantity =
        Account::quantity_held_as_of(asset_transactions, asset_id, from_chrono(period_end));
    if quantity <= 0 {
        return 0;
    }
    let Some(priced) = priced_assets.get(asset_id) else {
        return 0;
    };
    if priced.class == AssetClass::Cash {
        return 0;
    }
    let rate = rate_map
        .get(&(priced.currency.clone(), period_end))
        .copied();
    let value = unit_value_as_of(
        priced,
        asset_transactions,
        asset_id,
        account_currency,
        method,
        rate,
        period_end,
    )
    .map_or(0, |unit_value| {
        quantity as i128 * unit_value / QUANTITY_UNIT
    });
    debug_assert!(
        value <= i64::MAX as i128 && value >= i64::MIN as i128,
        "holding_end_value_as_of i64 overflow: {value}"
    );
    value as i64
}

/// PRF-085 — the close date of ONE asset's position as of `period_end`: the date
/// of the last transaction that brought the replayed quantity to zero, when the
/// position is closed (quantity ≤ 0) as of `period_end`. `None` while the
/// position is open or was never held. A later purchase reopens the position and
/// clears any earlier close. Quantity semantics mirror
/// `Account::reconstruct_holding_as_of` (same type arms, same ordering).
///
/// `asset_transactions` must be pre-filtered to the asset being measured.
pub(crate) fn holding_close_date_as_of(
    asset_transactions: &[Transaction],
    period_end: NaiveDate,
) -> Option<NaiveDate> {
    let mut dated: Vec<&Transaction> = asset_transactions
        .iter()
        .filter(|t| parse_date(&iso_text(t.date)).is_some_and(|d| d <= period_end))
        .collect();
    dated.sort_by(|a, b| a.replay_order(b));

    let mut quantity: i128 = 0;
    let mut close_date: Option<NaiveDate> = None;
    for transaction in dated {
        let before = quantity;
        match transaction.transaction_type.unit_move() {
            UnitMove::BroughtIn | UnitMove::Credited => quantity += transaction.quantity as i128,
            UnitMove::TakenOut => quantity -= transaction.quantity as i128,
            UnitMove::Rescaled => quantity = quantity * transaction.factor() as i128 / MICRO,
            UnitMove::Unmoved => {}
        }
        if before > 0 && quantity <= 0 {
            close_date = parse_date(&iso_text(transaction.date));
        }
    }
    if quantity <= 0 {
        close_date
    } else {
        None
    }
}
