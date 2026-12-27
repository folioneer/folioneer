use super::test_fixtures::{day, transaction_on};
use super::*;
use crate::context::account::EntryDate;
use crate::shared::domain::iso_date::day as iso_day;
use crate::shared::domain::quantity::from_surface;

fn position_trades(parts: &[Transaction], asset: &str) -> Vec<i64> {
    let positioned = position_transactions(parts, asset);
    let refs: Vec<&Transaction> = positioned.iter().collect();
    let mut amounts: Vec<i64> = position_flows(&refs)
        .trades
        .iter()
        .map(|flow| flow.amount)
        .collect();
    amounts.sort();
    amounts
}

// SHX-027 — in a position's performance a share exchange's given side leaves, and its
// received side enters, at the value of the shares received; the cash part leaves at the
// cash credited.
#[test]
fn shx_027_the_sides_move_their_positions_at_the_value_received() {
    let parts = test_fixtures::an_exchange_worth_800();
    assert_eq!(
        position_trades(&parts, "old"),
        vec![-800_000_000, -100_000_000],
        "out at 4 × 200, cash at 100"
    );
    assert_eq!(
        position_trades(&parts, "new"),
        vec![800_000_000],
        "in at 4 × 200"
    );
}

// SHX-027 — without a value of the shares received, the sides take the received side's cost.
#[test]
fn shx_027_without_a_value_the_sides_take_the_received_cost() {
    let mut parts = test_fixtures::an_exchange_worth_800();
    for part in &mut parts {
        part.value_received = None;
    }
    assert_eq!(position_trades(&parts, "new"), vec![444_444_445]);
    assert_eq!(
        position_trades(&parts, "old"),
        vec![-444_444_445, -100_000_000]
    );
}

// FXR-035/042 — period_end_dates must pre-resolve a rate for every date the
// build_* methods actually value (end_value_as_of), or a foreign holding
// silently degrades to 0 (FXR-034). Lock that the FX pre-resolution set is a
// superset of every valued date the shared period series exposes.
#[test]
fn period_end_dates_cover_every_valued_date() {
    let earliest = NaiveDate::from_ymd_opt(2022, 3, 15).expect("valid date");
    let today = NaiveDate::from_ymd_opt(2024, 6, 10).expect("valid date");

    // Yearly ends, monthly ends and YTD baselines.
    let dates = rates::period_end_dates(earliest, today);
    for period in year_periods(earliest, today) {
        assert!(
            dates.contains(&period.period_end),
            "yearly period_end {} not pre-resolved",
            period.period_end
        );
    }
    for period in month_periods(earliest, today) {
        assert!(
            dates.contains(&period.period_end),
            "monthly period_end {} not pre-resolved",
            period.period_end
        );
        assert!(
            dates.contains(&period.year_start_baseline),
            "YTD baseline {} not pre-resolved",
            period.year_start_baseline
        );
    }
}

// The month walk is a bounded range: a first date in a month after today's
// yields no period at all, and the span from the first month to today's is
// exact, ending on today.
#[test]
fn month_periods_are_a_bounded_range_ending_today() {
    let today = NaiveDate::from_ymd_opt(2026, 9, 14).expect("valid date");
    let next_month = NaiveDate::from_ymd_opt(2026, 10, 1).expect("valid date");
    assert!(month_periods(next_month, today).is_empty());

    let earliest = NaiveDate::from_ymd_opt(2025, 11, 20).expect("valid date");
    let periods = month_periods(earliest, today);
    let months: Vec<(i32, u32)> = periods.iter().map(|p| (p.year, p.month)).collect();
    assert_eq!(
        months,
        vec![
            (2025, 11),
            (2025, 12),
            (2026, 1),
            (2026, 2),
            (2026, 3),
            (2026, 4),
            (2026, 5),
            (2026, 6),
            (2026, 7),
            (2026, 8),
            (2026, 9),
        ]
    );
    assert_eq!(
        periods[0].period_start,
        NaiveDate::from_ymd_opt(2025, 11, 1).expect("valid date")
    );
    assert_eq!(periods.last().map(|p| p.period_end), Some(today));
}

// PRF-032 — a negative Dietz denominator (weighted outflows exceeding the
// start value plus weighted inflows) must yield an absent percentage, never a
// sign-flipped one: an account holding 10_000 that liquidates for 12_000 and
// withdraws it early in the period gained 2_000 but has a negative average
// capital base for the rest of the window.
#[test]
fn negative_dietz_denominator_yields_absent_pct_not_sign_flip() {
    let period_start = NaiveDate::from_ymd_opt(2026, 1, 1).expect("valid date");
    let period_end = NaiveDate::from_ymd_opt(2026, 12, 31).expect("valid date");
    let withdrawal = DatedFlow {
        date: NaiveDate::from_ymd_opt(2026, 1, 5).expect("valid date"),
        amount: -12_000_000_000,
    };

    let metric =
        metric_for_span_over_flows(&[withdrawal], 10_000_000_000, 0, period_start, period_end);

    assert_eq!(metric.gain, 2_000_000_000, "realized gain must be reported");
    assert_eq!(
        metric.pct, None,
        "negative denominator must suppress pct, not flip its sign"
    );
}

// PRF-032 — the lifetime variant of the same breakdown: weighted withdrawals
// exceed weighted deposits over a since-inception span (start value 0).
#[test]
fn lifetime_weighted_withdrawals_above_deposits_yield_absent_pct() {
    let inception = NaiveDate::from_ymd_opt(2020, 1, 1).expect("valid date");
    let period_end = NaiveDate::from_ymd_opt(2026, 12, 31).expect("valid date");
    // Deposit on day one (weight 1), withdraw more shortly after (weight ≈ 1):
    // net weighted flow is negative while the account still gained overall.
    let flows = [
        DatedFlow {
            date: inception,
            amount: 10_000_000_000,
        },
        DatedFlow {
            date: NaiveDate::from_ymd_opt(2020, 1, 10).expect("valid date"),
            amount: -12_000_000_000,
        },
    ];

    let metric = metric_for_span_over_flows(&flows, 0, 500_000_000, inception, period_end);

    assert_eq!(metric.gain, 2_500_000_000);
    assert_eq!(metric.pct, None);
}

// PRF-085 — the close-date probe's reopen/re-close state machine, pinned
// DB-free: only the LAST transition to zero counts, and any state with
// quantity > 0 as of the probe date reports the position open (None).
#[test]
fn holding_close_date_tracks_the_last_transition_to_zero() {
    let tx = |transaction_type: TransactionType, date: &str, quantity: i64| {
        Transaction::new(
            "acc".to_string(),
            "asset".to_string(),
            transaction_type,
            EntryDate::on_the_day(iso_day(date)),
            from_surface(quantity),
            1_000_000,
            1_000_000,
            0,
            quantity,
            None,
            None,
        )
        .unwrap()
    };
    let date = |raw: &str| parse_date(raw).unwrap();
    let transactions = vec![
        tx(TransactionType::Purchase, "2024-01-10", 10_000_000),
        tx(TransactionType::Sell, "2024-03-01", 10_000_000),
        tx(TransactionType::Purchase, "2024-06-01", 5_000_000),
        tx(TransactionType::Sell, "2024-08-01", 2_000_000),
        tx(TransactionType::Sell, "2024-10-01", 3_000_000),
    ];

    assert_eq!(
        holding_close_date_as_of(&transactions, date("2024-02-01")),
        None,
        "open position before any sell"
    );
    assert_eq!(
        holding_close_date_as_of(&transactions, date("2024-04-01")),
        Some(date("2024-03-01")),
        "closed by the sell-to-zero"
    );
    assert_eq!(
        holding_close_date_as_of(&transactions, date("2024-07-01")),
        None,
        "the re-buy reopens the position"
    );
    assert_eq!(
        holding_close_date_as_of(&transactions, date("2024-09-01")),
        None,
        "a partial sell leaves the position open"
    );
    assert_eq!(
        holding_close_date_as_of(&transactions, date("2024-12-31")),
        Some(date("2024-10-01")),
        "re-closed: only the LAST transition to zero counts"
    );
    assert_eq!(
        holding_close_date_as_of(&[], date("2024-12-31")),
        None,
        "never held"
    );
}

// PRF-085 — a split rescales the quantity the close-date probe follows: a sale of
// what was held before a 2 for 1 leaves the position open, a sale of twice that
// closes it on its date. An event that leaves a quantity of 0 at 0 closes nothing.
#[test]
fn holding_close_date_follows_a_split_and_ignores_events_on_nothing() {
    let held_then_split = |sold: i64| {
        vec![
            transaction_on("asset", TransactionType::Purchase, "2024-01-10", 10_000_000),
            transaction_on("asset", TransactionType::Split, "2024-02-01", 2_000_000),
            transaction_on("asset", TransactionType::Sell, "2024-03-01", sold),
        ]
    };
    assert_eq!(
        holding_close_date_as_of(&held_then_split(10_000_000), day("2024-12-31")),
        None
    );
    assert_eq!(
        holding_close_date_as_of(&held_then_split(20_000_000), day("2024-12-31")),
        Some(day("2024-03-01"))
    );

    let dividend_on_nothing = [transaction_on(
        "asset",
        TransactionType::Dividend,
        "2024-05-01",
        1_000_000,
    )];
    assert_eq!(
        holding_close_date_as_of(&dividend_on_nothing, day("2024-12-31")),
        None
    );
}

// PRF-071/PRF-086 — the dates whose flows are valued at the market: opening
// balances. Free shares, interest and trades are none of them.
#[test]
fn market_valued_flow_dates_are_those_of_opening_balances() {
    let transactions = [
        transaction_on(
            "asset",
            TransactionType::FreeShares,
            "2024-01-10",
            1_000_000,
        ),
        transaction_on(
            "asset",
            TransactionType::OpeningBalance,
            "2024-02-10",
            1_000_000,
        ),
        transaction_on("asset", TransactionType::Interest, "2024-03-10", 1_000_000),
        transaction_on(
            "system-cash-eur",
            TransactionType::Interest,
            "2024-04-10",
            1_000_000,
        ),
        transaction_on("asset", TransactionType::Purchase, "2024-05-10", 1_000_000),
    ];
    assert_eq!(
        market_valued_flow_dates(&transactions),
        BTreeSet::from([day("2024-02-10")])
    );
}

// INT-023 — interest on the cash line adds its quantity to the cash an account is
// worth; PRF-030 — a withdrawal is a negative flow.
#[test]
fn cash_interest_adds_to_the_end_value_and_a_withdrawal_is_a_negative_flow() {
    let transactions = [
        transaction_on(
            "system-cash-eur",
            TransactionType::Deposit,
            "2024-01-10",
            100_000_000,
        ),
        transaction_on(
            "system-cash-eur",
            TransactionType::Interest,
            "2024-02-10",
            5_000_000,
        ),
        transaction_on(
            "system-cash-eur",
            TransactionType::Withdrawal,
            "2024-03-10",
            30_000_000,
        ),
    ];
    let no_assets = HashMap::new();
    let no_rates = RateMap::new();
    assert_eq!(
        end_value_as_of(
            &transactions,
            &no_assets,
            &no_rates,
            "EUR",
            CostBasisMethod::default(),
            day("2024-02-28")
        ),
        105_000_000
    );
    let flows: Vec<(NaiveDate, i64)> =
        external_cash_flows_windowed(&transactions, &no_assets, &no_rates, "EUR")
            .iter()
            .map(|flow| (flow.date, flow.amount))
            .collect();
    assert_eq!(
        flows,
        vec![
            (day("2024-01-10"), 100_000_000),
            (day("2024-03-10"), -30_000_000)
        ]
    );
}

// PRF-082 / FXR-042 — a holding in another currency is worth its quantity at its
// price converted at the rate of the day: 3 units at 10 USD, 0.9 EUR a dollar.
#[test]
fn a_foreign_holding_end_value_converts_the_price_at_the_day_rate() {
    let transactions = [transaction_on(
        "asset-1",
        TransactionType::Purchase,
        "2024-01-10",
        3_000_000,
    )];
    let priced = HashMap::from([(
        "asset-1".to_string(),
        priced_with(vec![price_at("2024-01-10", 10_000_000)]),
    )]);
    let period_end = day("2024-06-30");
    let rates = RateMap::from([(("USD".to_string(), period_end), 900_000)]);
    assert_eq!(
        holding_end_value_as_of(
            &transactions,
            "asset-1",
            &priced,
            &rates,
            "EUR",
            CostBasisMethod::default(),
            period_end
        ),
        27_000_000
    );
    assert_eq!(
        holding_end_value_as_of(
            &transactions,
            "asset-1",
            &priced,
            &RateMap::new(),
            "EUR",
            CostBasisMethod::default(),
            period_end
        ),
        3_000_000,
        "no rate that day: its cost (FXR-034)"
    );
}

// PRF-032 — a flow weighs by the share of the period it was present for: 100 added
// at mid-year to 100 held weighs 50, so a gain of 30 is 20 %. A period of no day
// weighs nothing and divides by nothing.
#[test]
fn a_flow_weighs_by_the_days_it_was_present() {
    let deposit = DatedFlow {
        date: day("2023-07-02"),
        amount: 100_000_000,
    };
    let year = metric_for_span_over_flows(
        &[deposit],
        100_000_000,
        230_000_000,
        day("2023-01-01"),
        day("2023-12-31"),
    );
    assert_eq!(year.gain, 30_000_000);
    assert_eq!(year.pct, Some(20_000_000));

    let same_day = metric_for_span_over_flows(
        &[DatedFlow {
            date: day("2023-07-02"),
            amount: 100_000_000,
        }],
        100_000_000,
        230_000_000,
        day("2023-07-02"),
        day("2023-07-02"),
    );
    assert_eq!(same_day.pct, Some(30_000_000));
}

// PRF-083 — only the dividends received within the period, its first and last day
// included, add to a position's gain.
#[test]
fn a_dividend_outside_the_period_adds_nothing_to_the_gain() {
    let dividend = |date: &str| DatedFlow {
        date: day(date),
        amount: 7_000_000,
    };
    let metric = holding_performance_for_span_over_flows(
        &PositionDays::read(&[], None, Transfers::MoveUnits),
        &[],
        &[
            dividend("2022-12-31"),
            dividend("2023-01-01"),
            dividend("2023-06-30"),
            dividend("2023-12-31"),
            dividend("2024-01-01"),
        ],
        100_000_000,
        100_000_000,
        day("2023-01-01"),
        day("2023-12-31"),
    );
    assert_eq!(metric.gain, 21_000_000);
}

fn price_at(date: &str, price: i64) -> AssetPrice {
    AssetPrice {
        asset_id: "asset-1".to_string(),
        date: iso_day(date),
        price,
        source: crate::context::asset::AssetPriceSource::Manual,
    }
}

fn priced_with(prices: Vec<AssetPrice>) -> PricedAsset {
    PricedAsset {
        currency: "USD".to_string(),
        class: AssetClass::Stocks,
        prices,
    }
}

// #824 / PRF-022 / PRF-022A / FXR-034 — one unit's value in the account's currency: its
// recorded price first, converted at the rate and none without one; with no recorded
// price, the holding's average cost on the date, already in the account's currency —
// a sale revalues nothing — and none when nothing is held.
#[test]
fn prf_022a_one_unit_is_worth_its_recorded_price_then_its_average_cost() {
    let bought = |date: &str, unit_cost: i64| {
        let mut purchase = transaction_on("asset-1", TransactionType::Purchase, date, 1_000_000);
        purchase.unit_price = unit_cost;
        purchase.total_amount = unit_cost;
        purchase
    };
    let mut sold = transaction_on("asset-1", TransactionType::Sell, "2024-05-01", 1_000_000);
    sold.unit_price = 300_000_000;
    sold.total_amount = 300_000_000;
    let transactions = vec![
        bought("2024-03-01", 100_000_000),
        bought("2024-04-01", 200_000_000),
        sold,
    ];
    let value = |priced: &PricedAsset, rate, date: &str| {
        unit_value_as_of(
            priced,
            &transactions,
            "asset-1",
            "EUR",
            CostBasisMethod::default(),
            rate,
            day(date),
        )
    };
    let unpriced = priced_with(Vec::new());
    assert_eq!(
        value(&unpriced, None, "2024-02-28"),
        None,
        "nothing held yet"
    );
    assert_eq!(value(&unpriced, None, "2024-03-15"), Some(100_000_000));
    assert_eq!(value(&unpriced, None, "2024-04-15"), Some(150_000_000));
    assert_eq!(
        value(&unpriced, None, "2024-06-30"),
        Some(150_000_000),
        "a sale at 300 revalues nothing"
    );
    let priced = priced_with(vec![price_at("2024-06-01", 200_000_000)]);
    assert_eq!(
        value(&priced, Some(900_000), "2024-06-30"),
        Some(180_000_000)
    );
    assert_eq!(
        value(&priced, None, "2024-06-30"),
        Some(150_000_000),
        "FXR-034"
    );
    assert_eq!(value(&priced, None, "2024-04-15"), Some(150_000_000));
}

// #824 / PRF-022B / PRF-082 — the cost of a holding with no recorded price follows the
// account's replay: a split leaves it as it was, and a transfer carries the average
// cost, so the two accounts together are worth what the one was.
#[test]
fn prf_022b_a_split_and_a_transfer_leave_an_unpriced_holding_s_value_as_it_was() {
    let moved = |kind, date: &str, units: i64, total: i64| {
        let mut transaction = transaction_on("asset-1", kind, date, units);
        transaction.total_amount = total;
        transaction.unit_price = total * 1_000_000 / units;
        transaction
    };
    let unpriced = HashMap::from([("asset-1".to_string(), priced_with(Vec::new()))]);
    let worth = |transactions: &[Transaction], date: &str| {
        holding_end_value_as_of(
            transactions,
            "asset-1",
            &unpriced,
            &RateMap::new(),
            "EUR",
            CostBasisMethod::default(),
            day(date),
        )
    };
    let mut sending = vec![
        moved(
            TransactionType::Purchase,
            "2024-03-01",
            1_000_000,
            100_000_000,
        ),
        moved(
            TransactionType::Purchase,
            "2024-04-01",
            1_000_000,
            200_000_000,
        ),
    ];
    assert_eq!(worth(&sending, "2024-04-30"), 300_000_000);
    // The account's value counts the same 300, beside the cash the purchases took.
    assert_eq!(
        end_value_as_of(
            &sending,
            &unpriced,
            &RateMap::new(),
            "EUR",
            CostBasisMethod::default(),
            day("2024-04-30"),
        ),
        0
    );

    sending.push(transaction_on(
        "asset-1",
        TransactionType::Split,
        "2024-05-01",
        2_000_000,
    ));
    assert_eq!(
        worth(&sending, "2024-05-31"),
        300_000_000,
        "a 2-for-1 split"
    );

    // Half of it — 2 of the 4 units, at the average cost of 75 — moves to another account.
    sending.push(moved(
        TransactionType::TransferOut,
        "2024-06-01",
        2_000_000,
        150_000_000,
    ));
    let receiving = vec![moved(
        TransactionType::TransferIn,
        "2024-06-01",
        2_000_000,
        150_000_000,
    )];
    assert_eq!(worth(&sending, "2024-06-30"), 150_000_000);
    assert_eq!(worth(&receiving, "2024-06-30"), 150_000_000);
}

// WOF-023 (#550) — a write-off is neither an external cash flow nor a position flow:
// the value it takes out is a loss of the position.
#[test]
fn wof_023_a_write_off_is_no_flow() {
    let write_off = Transaction::write_off(
        "acc".into(),
        "asset-1".into(),
        EntryDate::on_the_day(iso_day("2024-03-01")),
        from_surface(2_000_000),
        crate::context::account::WriteOffReason::Lost,
        None,
    )
    .expect("write-off");
    assert!(external_cash_flows(std::slice::from_ref(&write_off)).is_empty());
    let flows = position_flows(&[&write_off]);
    assert!(flows.trades.is_empty() && flows.dividends.is_empty());
}

// MKT-193A (#528) — closes recorded as traded (not adjusted for a later split) and the
// split recorded as a transaction value the position without a jump across the split
// date: 10 shares at 2,000 before a 20-for-1 split are 200 shares at 100 after it.
#[test]
fn a_split_recorded_with_closes_as_traded_values_the_holding_without_a_jump() {
    let transactions = vec![
        test_fixtures::transaction_on(
            "asset-1",
            TransactionType::Purchase,
            "2022-01-10",
            10_000_000,
        ),
        test_fixtures::transaction_on("asset-1", TransactionType::Split, "2022-07-18", 20_000_000),
    ];
    let priced = HashMap::from([(
        "asset-1".to_string(),
        priced_with(vec![
            price_at("2022-07-15", 2_000_000_000),
            price_at("2022-07-18", 100_000_000),
        ]),
    )]);
    let value_on = |date: &str| {
        holding_end_value_as_of(
            &transactions,
            "asset-1",
            &priced,
            &RateMap::new(),
            "USD",
            CostBasisMethod::default(),
            day(date),
        )
    };

    assert_eq!(value_on("2022-07-15"), 20_000_000_000);
    assert_eq!(value_on("2022-07-18"), 20_000_000_000);
}

// PRF-022 carry-forward: the reverse scan over an ascending-sorted price vec
// returns the latest price dated on or before the query date.
#[test]
fn price_as_of_returns_latest_price_on_or_before_date() {
    let priced = priced_with(vec![
        price_at("2024-01-10", 100_000_000),
        price_at("2024-03-15", 120_000_000),
        price_at("2024-06-01", 130_000_000),
    ]);

    // Between two observations — carries the earlier one forward.
    let mid = NaiveDate::from_ymd_opt(2024, 4, 1).expect("valid date");
    assert_eq!(priced.price_as_of(mid), Some(120_000_000));

    // Exact-match date qualifies (boundary is inclusive).
    let exact = NaiveDate::from_ymd_opt(2024, 6, 1).expect("valid date");
    assert_eq!(priced.price_as_of(exact), Some(130_000_000));
}

#[test]
fn price_as_of_returns_none_when_all_prices_postdate() {
    let priced = priced_with(vec![price_at("2024-03-15", 120_000_000)]);
    let before = NaiveDate::from_ymd_opt(2024, 1, 1).expect("valid date");
    assert_eq!(priced.price_as_of(before), None);
}

#[test]
fn price_as_of_returns_none_on_empty_price_list() {
    let priced = priced_with(Vec::new());
    let date = NaiveDate::from_ymd_opt(2024, 1, 1).expect("valid date");
    assert_eq!(priced.price_as_of(date), None);
}

use crate::context::account::{
    AccountService, MockAccountRepository, MockHoldingRepository, MockTransactionRepository,
};
use crate::context::asset::{
    Asset, AssetCategory, AssetService, MockAssetCategoryRepository, MockAssetPriceRepository,
    MockAssetRepository, SYSTEM_CATEGORY_ID,
};
use crate::context::currency::domain::{
    CurrencyRate, CurrencyRateSource, MockCurrencyPairRepository, MockCurrencyRateRepository,
};
use crate::context::currency::CurrencyService;

/// Accounts any reading of which fails the test: a recorded rate needs no purchase (FXR-038).
fn unread_accounts() -> AccountService {
    AccountService::new(
        Box::new(MockAccountRepository::new()),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    )
}

fn euro_account() -> Account {
    Account::new("Broker".into(), String::new(), "EUR".into(), false).expect("account")
}

fn priced_asset(currency: &str, class: AssetClass) -> PricedAsset {
    PricedAsset {
        currency: currency.to_string(),
        class,
        prices: Vec::new(),
    }
}

fn currency_service_with_fixed_rate(
    rate_micros: i64,
    expected_resolutions: usize,
) -> CurrencyService {
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .times(expected_resolutions)
        .returning(move |from_currency, to_currency, as_of| {
            Ok(Some(CurrencyRate::from_storage(
                from_currency.to_string(),
                to_currency.to_string(),
                as_of.to_string(),
                rate_micros,
                CurrencyRateSource::Manual,
            )))
        });
    CurrencyService::new(
        Box::new(MockCurrencyPairRepository::new()),
        Box::new(rate_repo),
    )
}

// FXR-035/042 — the caller-supplied date list bounds the FX pre-resolution:
// exactly one repository lookup per (foreign currency × requested date) pair,
// with cash and account-currency holdings excluded. The `.times(2)` mock
// expectation fails the test if any other date is resolved.
#[tokio::test]
async fn load_rate_map_for_dates_resolves_only_the_requested_pairs() {
    let currency_service = currency_service_with_fixed_rate(900_000, 2);
    let (accounts, assets) = (
        unread_accounts(),
        asset_service_with_usd_stock_and_eur_cash(),
    );
    let rates = UsableRates::new(&accounts, &assets, &currency_service);
    let mut priced_assets = HashMap::new();
    priced_assets.insert(
        "usd-stock".to_string(),
        priced_asset("USD", AssetClass::Stocks),
    );
    priced_assets.insert(
        "eur-stock".to_string(),
        priced_asset("EUR", AssetClass::Stocks),
    );
    priced_assets.insert(
        "system-cash-eur".to_string(),
        priced_asset("EUR", AssetClass::Cash),
    );

    let baseline = NaiveDate::from_ymd_opt(2025, 12, 31).expect("valid date");
    let today = NaiveDate::from_ymd_opt(2026, 6, 15).expect("valid date");
    let rate_map =
        load_rate_map_for_dates(&rates, &euro_account(), &priced_assets, &[baseline, today])
            .await
            .expect("rate map");

    assert_eq!(rate_map.len(), 2);
    assert_eq!(rate_map.get(&("USD".to_string(), baseline)), Some(&900_000));
    assert_eq!(rate_map.get(&("USD".to_string(), today)), Some(&900_000));
}

// FXR-035 — without foreign holding currencies the map is empty and the
// currency repository is never queried (`.times(0)` on the mock).
#[tokio::test]
async fn load_rate_map_for_dates_returns_empty_map_without_foreign_currencies() {
    let currency_service = currency_service_with_fixed_rate(900_000, 0);
    let (accounts, assets) = (
        unread_accounts(),
        asset_service_with_usd_stock_and_eur_cash(),
    );
    let rates = UsableRates::new(&accounts, &assets, &currency_service);
    let mut priced_assets = HashMap::new();
    priced_assets.insert(
        "eur-stock".to_string(),
        priced_asset("EUR", AssetClass::Stocks),
    );
    priced_assets.insert(
        "system-cash-eur".to_string(),
        priced_asset("EUR", AssetClass::Cash),
    );

    let today = NaiveDate::from_ymd_opt(2026, 6, 15).expect("valid date");
    let rate_map = load_rate_map_for_dates(&rates, &euro_account(), &priced_assets, &[today])
        .await
        .expect("rate map");

    assert!(rate_map.is_empty());
}

fn asset_category() -> AssetCategory {
    AssetCategory::from_storage(
        SYSTEM_CATEGORY_ID.to_string(),
        "generic.uncategorized".to_string(),
    )
}

fn asset_service_with_usd_stock_and_eur_cash() -> AssetService {
    let mut asset_repo = MockAssetRepository::new();
    asset_repo.expect_get_by_id().returning(|asset_id| {
        Ok(Some(match asset_id {
            "system-cash-eur" => Asset::restore(
                "system-cash-eur".to_string(),
                crate::context::asset::AssetKind::Cash,
                "Cash".to_string(),
                AssetClass::Cash,
                asset_category(),
                "EUR".to_string(),
                1,
                "EUR".to_string(),
                None,
                false,
                None,
                false,
                false,
            ),
            _ => Asset::restore(
                "usd-stock".to_string(),
                crate::context::asset::AssetKind::Custom,
                "US Stock".to_string(),
                AssetClass::Stocks,
                asset_category(),
                "USD".to_string(),
                1,
                "USTK".to_string(),
                None,
                false,
                None,
                false,
                false,
            ),
        }))
    });
    let mut price_repo = MockAssetPriceRepository::new();
    price_repo.expect_get_all_for_asset().returning(|_| {
        Ok(vec![
            price_at("2025-12-15", 100_000_000),
            price_at("2026-06-01", 120_000_000),
        ])
    });
    AssetService::new(
        Box::new(asset_repo),
        Box::new(MockAssetCategoryRepository::new()),
        Box::new(price_repo),
    )
}

// PRF-034/FXR-042 — foreign-holding YTD fixture: EUR account, 1000 EUR
// deposited and 10 units of a 100-USD stock bought in the prior year at
// rate 0.9 USD→EUR. Baseline (prior 31 Dec) = 100 cash + 10 × 90 = 1000 EUR;
// today = 100 cash + 10 × 108 = 1180 EUR; no current-year flows, so YTD
// pct = 180 / 1000 = 18% (18_000_000 micro-percent). The `.times(2)` mock
// expectation locks the FX pre-resolution to the two consumed dates.
#[tokio::test]
async fn compute_current_ytd_pct_values_foreign_holding_at_baseline_and_today_only() {
    let asset_service = asset_service_with_usd_stock_and_eur_cash();
    let currency_service = currency_service_with_fixed_rate(900_000, 2);
    let transactions = vec![
        Transaction::new_deposit(
            "account-1".to_string(),
            "system-cash-eur".to_string(),
            EntryDate::on_the_day(iso_day("2025-01-10")),
            1_000_000_000,
            None,
        )
        .expect("valid deposit"),
        Transaction::new(
            "account-1".to_string(),
            "usd-stock".to_string(),
            TransactionType::Purchase,
            EntryDate::on_the_day(iso_day("2025-02-01")),
            from_surface(10_000_000),
            100_000_000,
            900_000,
            0,
            900_000_000,
            None,
            None,
        )
        .expect("valid purchase"),
    ];
    let today = NaiveDate::from_ymd_opt(2026, 6, 15).expect("valid date");

    let ytd_pct = compute_current_ytd_pct(
        &euro_account(),
        &asset_service,
        &UsableRates::new(&unread_accounts(), &asset_service, &currency_service),
        &transactions,
        today,
    )
    .await
    .expect("ytd computation");

    assert_eq!(ytd_pct, Some(18_000_000));
}

/// Figures the tests of the valuation, the performance series and the global performance
/// compute by hand.
pub(crate) mod test_fixtures {
    use super::super::*;
    use crate::context::account::EntryDate;
    use crate::shared::domain::iso_date::day as iso_day;

    /// SHX-027 — an exchange of 10 old for 4 new worth 200 each, 100 of cash paid, its sides
    /// at the cost the replay gives them (500 given up, 444.444445 received).
    pub(crate) fn an_exchange_worth_800() -> Vec<Transaction> {
        let entry = crate::context::account::ShareExchangeEntry {
            asset_given_id: "old".into(),
            asset_received_id: "new".into(),
            given_currency: "EUR".into(),
            received_currency: "EUR".into(),
            date: EntryDate::on_the_day(iso_day("2024-06-01")),
            quantity_given: 1_000_000_000,
            quantity_received: 400_000_000,
            cash_paid: Some((100_000_000, 1_000_000)),
            value_received: Some(200_000_000),
            value_rate: 1_000_000,
            note: None,
            spin_off: false,
            spin_off_percentage: None,
            fraction: None,
        };
        let mut parts = Transaction::share_exchange_parts("x", "acc", entry).expect("parts");
        for part in &mut parts {
            part.total_amount = match part.transaction_type {
                TransactionType::ShareExchangeGiven => 500_000_000,
                TransactionType::ShareExchangeReceived => 444_444_445,
                _ => part.total_amount,
            };
        }
        parts
    }

    /// A transaction of `amount` (quantity and total, in micros) on `asset_id`.
    pub(crate) fn transaction_on(
        asset_id: &str,
        transaction_type: TransactionType,
        date: &str,
        amount: i64,
    ) -> Transaction {
        Transaction::new(
            "acc".to_string(),
            asset_id.to_string(),
            transaction_type,
            EntryDate::on_the_day(iso_day(date)),
            if crate::core::cash::is_cash_asset(asset_id)
                || transaction_type == TransactionType::Split
            {
                amount
            } else {
                crate::shared::domain::quantity::from_surface(amount)
            },
            1_000_000,
            1_000_000,
            0,
            amount,
            None,
            None,
        )
        .expect("transaction")
    }

    pub(crate) fn day(raw: &str) -> NaiveDate {
        parse_date(raw).expect("date")
    }

    /// A dollar stock at 10 and a euro stock at 10, both priced since 2023.
    pub(crate) fn priced_assets() -> HashMap<String, PricedAsset> {
        let priced = |asset_id: &str, currency: &str| {
            (
                asset_id.to_string(),
                PricedAsset {
                    currency: currency.to_string(),
                    class: AssetClass::Stocks,
                    prices: vec![AssetPrice {
                        asset_id: asset_id.to_string(),
                        date: crate::shared::domain::iso_date::day("2023-01-01"),
                        price: 10_000_000,
                        source: crate::context::asset::AssetPriceSource::Manual,
                    }],
                },
            )
        };
        HashMap::from([priced("stock-usd", "USD"), priced("stock-eur", "EUR")])
    }

    /// A year of a dollar account: a deposit on the first day, a withdrawal, interest on
    /// the cash line, a dividend, an opening balance of 3 dollar shares, 2 free euro
    /// shares (2 dollars a euro that day), interest of 1 dollar share on the last day —
    /// and a deposit the day before and the day after the year.
    pub(crate) fn a_year_of_transactions() -> Vec<Transaction> {
        use TransactionType::*;
        vec![
            transaction_on("system-cash-usd", Deposit, "2023-12-31", 900_000_000),
            transaction_on("system-cash-usd", Deposit, "2024-01-01", 100_000_000),
            transaction_on("system-cash-usd", Withdrawal, "2024-02-01", 20_000_000),
            transaction_on("system-cash-usd", Interest, "2024-03-01", 4_000_000),
            transaction_on("stock-usd", Dividend, "2024-04-01", 6_000_000),
            transaction_on("stock-usd", OpeningBalance, "2024-05-01", 3_000_000),
            transaction_on("stock-eur", FreeShares, "2024-06-01", 2_000_000),
            transaction_on("stock-usd", Interest, "2024-12-31", 1_000_000),
            transaction_on("system-cash-usd", Deposit, "2025-01-01", 900_000_000),
        ]
    }

    pub(crate) fn euro_rate_on_the_grant_date() -> RateMap {
        RateMap::from([(("EUR".to_string(), day("2024-06-01")), 2_000_000)])
    }
}
