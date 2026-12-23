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
/// `pct` is `None` when the Dietz denominator
/// (`start_value + Σ flow × days_remaining / days_in_period`) is not positive —
/// which covers the not-held-and-no-flows case.
pub(crate) fn holding_performance_for_span(
    asset_transactions: &[&Transaction],
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> PerformanceMetric {
    let flows = position_flows(asset_transactions);
    holding_performance_for_span_over_flows(
        &flows.trades,
        &flows.dividends,
        start_value,
        end_value,
        period_start,
        period_end,
    )
}

/// PRF-083 over pre-extracted position flows: the position Simple Dietz for a
/// span whose trade flows and dividends are already signed dated amounts in the
/// reporting currency (`position_flows`, or currency-converted flows in a
/// cross-account aggregation, GPF-030). Flows dated outside
/// `[period_start, period_end]` are ignored; dividends within the window are
/// added to the gain: `gain = end_value − start_value − net_flow + dividends`.
/// `pct` is `None` when the Dietz denominator is not positive.
pub(crate) fn holding_performance_for_span_over_flows(
    trades: &[DatedFlow],
    dividends: &[DatedFlow],
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> PerformanceMetric {
    let (net_flow, weighted_flow) = net_and_weighted_flow(trades, period_start, period_end);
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
    let denominator = start_value as i128 + weighted_flow;
    let pct = if denominator <= 0 {
        None
    } else {
        Some((gain * PERCENT_SCALE / denominator) as i64)
    };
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

/// PRF-082 — market value of ONE asset's position as of `period_end`, in
/// account-currency micros: the quantity reconstructed from the asset's
/// transaction replay (PRF-021) valued at the carry-forward price (PRF-022) and
/// the FX rate at `period_end` (FXR-042), or at its cost with no recorded price
/// (PRF-022A). Contributes 0 when the position is not held, when a recorded price has
/// no usable rate as of the date (FXR-034), or when the scoped asset is the Cash class —
/// mirroring the priced-holding path of `end_value_as_of`, which never values the cash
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
        match transaction.transaction_type {
            TransactionType::Purchase
            | TransactionType::OpeningBalance
            | TransactionType::Deposit
            | TransactionType::FreeShares
            | TransactionType::Interest
            | TransactionType::TransferIn
            | TransactionType::ShareExchangeReceived => quantity += transaction.quantity as i128,
            TransactionType::Sell
            | TransactionType::Fraction
            | TransactionType::Withdrawal
            | TransactionType::AccountFee
            | TransactionType::ManagementFee
            | TransactionType::WriteOff
            | TransactionType::TransferOut
            | TransactionType::ShareExchangeGiven => quantity -= transaction.quantity as i128,
            // SPL-020 — a split rescales the running quantity (factor in `split_factor`).
            TransactionType::Split => {
                quantity = quantity * transaction.factor() as i128 / 1_000_000
            }
            TransactionType::Dividend | TransactionType::ShareExchangeCash => {}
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
