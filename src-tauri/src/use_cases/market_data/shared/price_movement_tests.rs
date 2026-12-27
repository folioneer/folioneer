use super::*;
use crate::context::asset::{AssetClass, AssetPriceSource};
use crate::shared::domain::iso_date::day;
use crate::use_cases::shared::global_value::AssetValuationFacts;

fn account(id: &str, name: &str, currency: &str) -> Account {
    Account::restore(
        id.to_string(),
        name.to_string(),
        String::new(),
        currency.to_string(),
        false,
    )
}

fn holding(asset_id: &str, quantity: i64) -> Holding {
    Holding::restore(
        "holding-1".to_string(),
        "acc-1".to_string(),
        asset_id.to_string(),
        crate::shared::domain::quantity::stored_for(asset_id, quantity),
        0,
        0,
        None,
    )
}

fn price(asset_id: &str, date: &str, price_micros: i64) -> AssetPrice {
    AssetPrice::restore(
        asset_id.to_string(),
        day(date),
        price_micros,
        AssetPriceSource::YahooFinance,
    )
}

/// The reference currency, with its own rate of one.
fn reference(currency: &str) -> ReferenceRates {
    ReferenceRates {
        currency: currency.to_string(),
        by_currency: HashMap::from([(currency.to_string(), 1_000_000)]),
    }
}

fn empty_snapshot() -> ValuationSnapshot {
    ValuationSnapshot {
        assets: HashMap::new(),
        prices: HashMap::new(),
        rates: HashMap::new(),
    }
}

// GPF-011 / PMV-040 — the movement totals are in the reference currency chosen: a CHF
// account counts in full, at the identity rate, in a CHF total.
#[test]
fn gpf_011_the_movement_total_is_in_the_reference_currency_chosen() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-1".to_string(),
        AssetValuationFacts {
            currency: "CHF".to_string(),
            class: AssetClass::Stocks,
        },
    );
    snapshot
        .rates
        .insert(("CHF".to_string(), "CHF".to_string()), 1_000_000);
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Swiss", "CHF")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-1", 1_000_000)],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("CHF"),
    };
    let fetched = HashMap::from([(
        "asset-1".to_string(),
        price("asset-1", "2026-09-11", 100_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(report.total_currency, "CHF");
    assert_eq!(report.total_after, 100_000_000);
}

// ── PMV-022 — the latest-wins overlay guard ─────────────────────────────

// PMV-022 — with no baseline price at all, the fetched price is applied.
#[test]
fn overlay_applies_when_no_baseline_price_exists() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-1".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    snapshot
        .rates
        .insert(("EUR".to_string(), "EUR".to_string()), 1_000_000);

    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-1", 1_000_000)],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let fetched = HashMap::from([(
        "asset-1".to_string(),
        price("asset-1", "2026-09-11", 100_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(
        report.rows[0].after, 100_000_000,
        "never-priced asset must take the fetched price"
    );
}

// PMV-022 / ADR-012 / MKT-118 — a fetched price dated BEFORE the baseline
// price must be invisible to the "after" reading: get_latest is
// ORDER BY date DESC LIMIT 1, so a past-dated write changes nothing the
// application would read.
#[test]
fn overlay_rejects_a_fetched_price_dated_before_the_baseline() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-1".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    snapshot.prices.insert(
        "asset-1".to_string(),
        price("asset-1", "2026-09-10", 100_000_000),
    );
    snapshot
        .rates
        .insert(("EUR".to_string(), "EUR".to_string()), 1_000_000);

    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-1", 1_000_000)],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 100_000_000)]),
        observed_from: Some("2026-09-10".to_string()),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    // A manual entry recorded a stale Friday close, dated BEFORE the stored latest (MKT-118).
    let fetched = HashMap::from([(
        "asset-1".to_string(),
        price("asset-1", "2026-09-05", 50_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(
        report.total_after, 100_000_000,
        "a fetched price dated before the baseline must leave the after-reading unchanged"
    );
    assert!(
        report.rows.is_empty(),
        "the account did not move once the stale write is ignored (PMV-030)"
    );
}

// PMV-022 — a fetched price dated AFTER the baseline is applied (latest wins).
#[test]
fn overlay_applies_a_fetched_price_dated_after_the_baseline() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-1".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    snapshot.prices.insert(
        "asset-1".to_string(),
        price("asset-1", "2026-09-10", 100_000_000),
    );
    snapshot
        .rates
        .insert(("EUR".to_string(), "EUR".to_string()), 1_000_000);

    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-1", 1_000_000)],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 100_000_000)]),
        observed_from: Some("2026-09-10".to_string()),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let fetched = HashMap::from([(
        "asset-1".to_string(),
        price("asset-1", "2026-09-11", 110_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(report.rows[0].after, 110_000_000);
    assert_eq!(report.rows[0].movement_pct, Some(10_000_000), "10.00% move");
}

// PMV-022 / MKT-025 — a fetched price sharing the baseline's own date is
// applied: the upsert replaced that row, so it IS the latest recorded price.
#[test]
fn overlay_applies_a_fetched_price_sharing_the_baseline_date() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-1".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    snapshot.prices.insert(
        "asset-1".to_string(),
        price("asset-1", "2026-09-10", 100_000_000),
    );
    snapshot
        .rates
        .insert(("EUR".to_string(), "EUR".to_string()), 1_000_000);

    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-1", 1_000_000)],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 100_000_000)]),
        observed_from: Some("2026-09-10".to_string()),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let fetched = HashMap::from([(
        "asset-1".to_string(),
        price("asset-1", "2026-09-10", 105_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(
        report.rows[0].after, 105_000_000,
        "an equal-date upsert must be applied"
    );
    assert_eq!(report.rows[0].movement_pct, Some(5_000_000), "5.00% move");
    assert_eq!(
        report.observed_to, None,
        "PMV-051: a price on the date the portfolio already carried does not advance it"
    );
}

// ── PMV-020 — rates are frozen at refresh start ─────────────────────────

// PMV-020 — both readings use the rate resolved at refresh start. The
// "after" reading here can ONLY see `baseline.snapshot.rates` — there is no
// other rate source in this function's signature — so a rate recorded later
// (FXR-075, FXR-110) cannot leak into it. This pins the exact converted value.
#[test]
fn after_reading_uses_the_rate_frozen_in_the_baseline_snapshot() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-usd".to_string(),
        AssetValuationFacts {
            currency: "USD".to_string(),
            class: AssetClass::Stocks,
        },
    );
    snapshot.prices.insert(
        "asset-usd".to_string(),
        price("asset-usd", "2026-09-01", 100_000_000),
    );
    // Frozen FX rate at refresh start: 0.90 USD→EUR.
    snapshot
        .rates
        .insert(("USD".to_string(), "EUR".to_string()), 900_000);

    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-usd", 1_000_000)],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 90_000_000)]),
        observed_from: Some("2026-09-01".to_string()),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let fetched = HashMap::from([(
        "asset-usd".to_string(),
        price("asset-usd", "2026-09-11", 120_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    // converted_price = 120 USD × 0.90 = 108 EUR; after = 1 unit × 108 EUR = 108_000_000.
    assert_eq!(
        report.rows[0].after, 108_000_000,
        "the after-reading must use the frozen 0.90 rate, not a different one"
    );
    assert_eq!(report.rows[0].movement_pct, Some(20_000_000), "20.00% move");
}

// ── PMV-032 — incomplete population ──────────────────────────────────────

// PMV-032 — the population is the account's ACTIVE holdings. A closed position
// (quantity <= 0) contributes nothing to either reading, so an unpriced asset it
// once held must not mark the row incomplete — otherwise an account that sold out
// of a delisted ticker carries the flag for good.
#[test]
fn pmv_032_a_closed_position_in_the_skip_set_does_not_list_its_account() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-x".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([("acc-1".to_string(), vec![holding("asset-x", 0)])]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let unpriced = HashSet::from(["asset-x".to_string()]);

    let report = build_report(baseline, &HashMap::new(), &unpriced);

    assert!(
        report.rows.is_empty(),
        "a closed position must not mark the account incomplete (PMV-032 population)"
    );
    assert_eq!(report.unchanged_accounts, 1);
}

// PMV-032 — an active holding in the MKT-171 skip set marks its row incomplete.
#[test]
fn row_is_incomplete_when_a_holding_is_in_the_unpriced_skip_set() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-x".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-x", 1_000_000)],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let unpriced = HashSet::from(["asset-x".to_string()]);

    let report = build_report(baseline, &HashMap::new(), &unpriced);

    assert!(
        report.rows[0].incomplete,
        "an attempted-but-unpriced holding must mark the row incomplete"
    );
}

// PMV-032 second condition / PMV-042 — an account with no usable
// account→EUR rate marks its row incomplete, contributes 0 to both totals,
// but its OWN row value is unaffected.
#[test]
fn unconvertible_account_contributes_zero_to_totals_but_keeps_its_own_row_value_and_marks_incomplete(
) {
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "GBP")],
        holdings_by_account: HashMap::from([("acc-1".to_string(), vec![])]),
        snapshot: empty_snapshot(),
        before_by_account: HashMap::from([("acc-1".to_string(), 500_000_000)]),
        observed_from: None,
        rate_missing_accounts: HashSet::from(["acc-1".to_string()]),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    assert_eq!(
        report.rows[0].before, 500_000_000,
        "the row's own value is unaffected"
    );
    assert!(report.rows[0].incomplete);
    assert_eq!(
        report.total_before, 0,
        "an unconvertible account contributes 0 to the total (PMV-042)"
    );
    assert_eq!(report.total_after, 0);
    assert!(
        report.incomplete,
        "PMV-043 — the report is incomplete when any row is"
    );
}

// PMV-032 — a system cash holding (MKT-116) and a refresh-locked holding
// (MKT-151) never appear in the skip set, so a row holding only those never
// marks incomplete — their stale price is the point of the exclusion.
#[test]
fn pmv_032_system_cash_and_locked_holdings_do_not_list_their_account() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "system-cash-eur".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Cash,
        },
    );
    snapshot.assets.insert(
        "asset-locked".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![
                holding("system-cash-eur", 100_000_000),
                holding("asset-locked", 1_000_000),
            ],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 100_000_000)]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    // Neither the cash asset nor the locked asset ever enters the fetch scope,
    // so neither ever appears in the skip set (MKT-116 / MKT-151 / ADR-014).
    let unpriced = HashSet::new();

    let report = build_report(baseline, &HashMap::new(), &unpriced);

    assert!(report.rows.is_empty());
    assert_eq!(report.unchanged_accounts, 1);
}

// PMV-043 — the report is incomplete when at least one row is.
#[test]
fn report_incomplete_is_true_when_any_row_is_incomplete() {
    let baseline = PriceMovementBaseline {
        accounts: vec![
            account("acc-1", "Alpha", "EUR"),
            account("acc-2", "Beta", "GBP"),
        ],
        holdings_by_account: HashMap::from([
            ("acc-1".to_string(), vec![]),
            ("acc-2".to_string(), vec![]),
        ]),
        snapshot: empty_snapshot(),
        before_by_account: HashMap::from([("acc-1".to_string(), 0), ("acc-2".to_string(), 0)]),
        observed_from: None,
        rate_missing_accounts: HashSet::from(["acc-2".to_string()]),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    assert!(report.incomplete);
}

// PMV-043 — the report is complete when no row is incomplete.
#[test]
fn report_incomplete_is_false_when_no_row_is_incomplete() {
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([("acc-1".to_string(), vec![])]),
        snapshot: empty_snapshot(),
        before_by_account: HashMap::from([("acc-1".to_string(), 100)]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    assert_eq!(report.rows.len(), 1);
    assert!(!report.incomplete);
}

// ── PMV-025 / PMV-031 — absence conditions ──────────────────────────────

// PMV-025 — no proportion is reported when the earlier value is zero or
// negative; the two values are still shown.
#[test]
fn movement_pct_is_none_when_before_is_not_positive() {
    let baseline = PriceMovementBaseline {
        accounts: vec![
            account("acc-1", "Zero", "EUR"),
            account("acc-2", "Negative", "EUR"),
        ],
        holdings_by_account: HashMap::from([
            (
                "acc-1".to_string(),
                vec![holding("system-cash-eur", 50_000_000)],
            ),
            ("acc-2".to_string(), vec![]),
        ]),
        snapshot: cash_snapshot(),
        before_by_account: HashMap::from([("acc-1".to_string(), 0), ("acc-2".to_string(), -100)]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    assert_eq!(report.rows.len(), 2);
    for row in &report.rows {
        assert_eq!(
            row.movement_pct, None,
            "row {} must carry no proportion",
            row.name
        );
    }
}

// PMV-031 — an unmoved account (before == after, both positive) carries no
// proportion; the entry stays distinguishable from PMV-025 because both
// values are shown and both are positive.
#[test]
fn movement_pct_is_none_when_unmoved_but_positive() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-1".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    snapshot.prices.insert(
        "asset-1".to_string(),
        price("asset-1", "2026-09-10", 100_000_000),
    );
    snapshot
        .rates
        .insert(("EUR".to_string(), "EUR".to_string()), 1_000_000);

    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-1", 1_000_000)],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 100_000_000)]),
        observed_from: Some("2026-09-10".to_string()),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    // The refresh could not price asset-1: the after-reading stays at the baseline price, and
    // the account is listed because it is incomplete (PMV-030).
    let unpriced = HashSet::from(["asset-1".to_string()]);
    let report = build_report(baseline, &HashMap::new(), &unpriced);

    assert_eq!(report.rows[0].before, 100_000_000);
    assert_eq!(report.rows[0].after, 100_000_000);
    assert_eq!(report.rows[0].movement_pct, None);
}

// ── PMV-027 / PMV-046 — movement as an amount ─────────────────────────────────────

fn cash_snapshot() -> ValuationSnapshot {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "system-cash-eur".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Cash,
        },
    );
    snapshot
        .rates
        .insert(("EUR".to_string(), "EUR".to_string()), 1_000_000);
    snapshot
}

// PMV-027/046 — each entry carries after minus before, signed, in its own
// currency; the total carries the difference of the two totals.
#[test]
fn movement_amount_is_the_signed_difference_per_entry_and_for_the_total() {
    let baseline = PriceMovementBaseline {
        accounts: vec![
            account("acc-1", "Alpha", "EUR"),
            account("acc-2", "Beta", "EUR"),
        ],
        holdings_by_account: HashMap::from([
            (
                "acc-1".to_string(),
                vec![holding("system-cash-eur", 150_000_000)],
            ),
            (
                "acc-2".to_string(),
                vec![holding("system-cash-eur", 50_000_000)],
            ),
        ]),
        snapshot: cash_snapshot(),
        before_by_account: HashMap::from([
            ("acc-1".to_string(), 100_000_000),
            ("acc-2".to_string(), 200_000_000),
        ]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    let amount_of = |id: &str| {
        report
            .rows
            .iter()
            .find(|row| row.account_id == id)
            .unwrap()
            .movement_amount
    };
    assert_eq!(amount_of("acc-1"), Some(50_000_000));
    assert_eq!(amount_of("acc-2"), Some(-150_000_000));
    assert_eq!(report.total_movement_amount, Some(-100_000_000));
}

// PMV-027 — the amount needs no positive earlier value: it is carried where
// PMV-025 withholds the proportion.
#[test]
fn movement_amount_is_carried_when_the_earlier_value_is_not_positive() {
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Negative", "EUR")],
        holdings_by_account: HashMap::from([("acc-1".to_string(), vec![])]),
        snapshot: cash_snapshot(),
        before_by_account: HashMap::from([("acc-1".to_string(), -100)]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    assert_eq!(report.rows[0].movement_pct, None);
    assert_eq!(report.rows[0].movement_amount, Some(100));
    assert_eq!(report.total_movement_amount, Some(100));
}

// PMV-031/045 — equal values carry no amount: an unmoved entry, and a total whose
// entries moved in opposite directions that cancel out.
#[test]
fn movement_amount_is_absent_for_an_unmoved_entry_and_an_unmoved_total() {
    let baseline = PriceMovementBaseline {
        accounts: vec![
            account("acc-1", "Alpha", "EUR"),
            account("acc-2", "Beta", "EUR"),
            account("acc-3", "Gamma", "EUR"),
        ],
        holdings_by_account: HashMap::from([
            (
                "acc-1".to_string(),
                vec![holding("system-cash-eur", 150_000_000)],
            ),
            (
                "acc-2".to_string(),
                vec![holding("system-cash-eur", 50_000_000)],
            ),
            (
                "acc-3".to_string(),
                vec![holding("system-cash-eur", 100_000_000)],
            ),
        ]),
        snapshot: cash_snapshot(),
        before_by_account: HashMap::from([
            ("acc-1".to_string(), 100_000_000),
            ("acc-2".to_string(), 100_000_000),
            ("acc-3".to_string(), 100_000_000),
        ]),
        observed_from: None,
        // Listed without having moved: a holding of it could not be converted (PMV-030).
        rate_missing_accounts: HashSet::from(["acc-3".to_string()]),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    let amounts: Vec<Option<i64>> = report.rows.iter().map(|row| row.movement_amount).collect();
    assert_eq!(amounts, vec![Some(50_000_000), Some(-50_000_000), None]);
    assert_eq!(report.total_before, 300_000_000);
    assert_eq!(report.total_after, 300_000_000);
    assert_eq!(report.total_movement_amount, None);
}

// ── PMV-030 / PMV-033 / PMV-034 — population, order, currency ──────────

// PMV-030 — an account that moved is listed, by a third of a cent too, and so is an
// incomplete one that did not move; the others are only counted, their values in the totals.
#[test]
fn pmv_030_only_the_accounts_that_moved_or_are_incomplete_are_listed() {
    let cash = |quantity| vec![holding("system-cash-eur", quantity)];
    let baseline = PriceMovementBaseline {
        accounts: vec![
            account("acc-1", "Broker", "EUR"),
            account("acc-2", "Euro fund", "EUR"),
            account("acc-3", "Old broker", "EUR"),
            account("acc-4", "Partial", "EUR"),
            account("acc-5", "Wallet", "EUR"),
        ],
        holdings_by_account: HashMap::from([
            ("acc-1".to_string(), cash(120_000_000)),
            ("acc-2".to_string(), cash(500_000_000)),
            ("acc-3".to_string(), vec![]),
            ("acc-4".to_string(), cash(30_000_000)),
            ("acc-5".to_string(), cash(403_333)),
        ]),
        snapshot: cash_snapshot(),
        before_by_account: HashMap::from([
            ("acc-1".to_string(), 100_000_000),
            ("acc-2".to_string(), 500_000_000),
            ("acc-3".to_string(), 0),
            ("acc-4".to_string(), 30_000_000),
            ("acc-5".to_string(), 400_000),
        ]),
        observed_from: None,
        rate_missing_accounts: HashSet::from(["acc-4".to_string()]),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    let listed: Vec<(&str, Option<i64>)> = report
        .rows
        .iter()
        .map(|row| (row.name.as_str(), row.movement_amount))
        .collect();
    assert_eq!(
        listed,
        [
            ("Broker", Some(20_000_000)),
            ("Partial", None),
            ("Wallet", Some(3_333)),
        ]
    );
    assert_eq!(report.unchanged_accounts, 2);
    // PMV-040 — the totals count the accounts left out.
    assert_eq!(report.total_before, 630_400_000);
    assert_eq!(report.total_after, 650_403_333);
}

// PMV-S2 — a movement of a third of a cent lists its account, with its amount and its
// proportion.
#[test]
fn pmv_s2_a_movement_of_less_than_a_cent_is_listed() {
    let mut snapshot = cash_snapshot();
    snapshot.assets.insert(
        "coin".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::DigitalAsset,
        },
    );
    snapshot
        .prices
        .insert("coin".to_string(), price("coin", "2026-09-10", 40_000_000));
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Wallet", "EUR")],
        holdings_by_account: HashMap::from([("acc-1".to_string(), vec![holding("coin", 10_000)])]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 400_000)]),
        observed_from: Some("2026-09-10".to_string()),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let fetched = HashMap::from([("coin".to_string(), price("coin", "2026-09-11", 40_333_300))]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].before, 400_000);
    assert_eq!(report.rows[0].after, 403_333);
    assert_eq!(report.rows[0].movement_amount, Some(3_333));
    assert_eq!(report.rows[0].movement_pct, Some(833_250), "+0.83 %");
}

// PMV-033 — the rows are ordered by name ascending regardless of input order.
#[test]
fn pmv_033_rows_are_sorted_by_name_ascending() {
    let baseline = PriceMovementBaseline {
        accounts: vec![
            account("acc-z", "Zeta", "EUR"),
            account("acc-a", "Alpha", "EUR"),
            account("acc-m", "Mid", "EUR"),
        ],
        holdings_by_account: HashMap::from([
            ("acc-z".to_string(), vec![]),
            ("acc-a".to_string(), vec![]),
            ("acc-m".to_string(), vec![]),
        ]),
        snapshot: empty_snapshot(),
        before_by_account: HashMap::from([
            ("acc-z".to_string(), 10),
            ("acc-a".to_string(), 30),
            ("acc-m".to_string(), 20),
        ]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    let names: Vec<&str> = report.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["Alpha", "Mid", "Zeta"]);
}

// PMV-033 — by name: the case ignored, an accented letter with its plain one.
#[test]
fn pmv_033_rows_come_by_name_case_and_accents_ignored() {
    let names_of = |names: &[&str]| -> Vec<String> {
        let baseline = PriceMovementBaseline {
            accounts: names
                .iter()
                .map(|name| account(name, name, "EUR"))
                .collect(),
            holdings_by_account: HashMap::new(),
            snapshot: empty_snapshot(),
            before_by_account: names.iter().map(|name| (name.to_string(), 10)).collect(),
            observed_from: None,
            rate_missing_accounts: HashSet::new(),
            reference: reference("EUR"),
        };
        build_report(baseline, &HashMap::new(), &HashSet::new())
            .rows
            .into_iter()
            .map(|row| row.name)
            .collect()
    };

    assert_eq!(
        names_of(&["Savings", "bank", "Alpha"]),
        ["Alpha", "bank", "Savings"]
    );
    assert_eq!(
        names_of(&["Zeta", "Épargne", "Factory", "epargne", "Depot"]),
        ["Depot", "epargne", "Épargne", "Factory", "Zeta"]
    );
    assert_eq!(
        names_of(&["Zurich", "Œuvres", "Paris", "Nord"]),
        ["Nord", "Œuvres", "Paris", "Zurich"]
    );
}

// PMV-034 — each row is expressed in its OWN account's currency, never converted.
#[test]
fn each_row_states_its_own_account_currency_not_converted() {
    let baseline = PriceMovementBaseline {
        accounts: vec![
            account("acc-eur", "Euro Acct", "EUR"),
            account("acc-usd", "Dollar Acct", "USD"),
        ],
        holdings_by_account: HashMap::from([
            ("acc-eur".to_string(), vec![]),
            ("acc-usd".to_string(), vec![]),
        ]),
        snapshot: empty_snapshot(),
        before_by_account: HashMap::from([
            ("acc-eur".to_string(), 100_000_000),
            ("acc-usd".to_string(), 100_000_000),
        ]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    let eur_row = report
        .rows
        .iter()
        .find(|r| r.account_id == "acc-eur")
        .unwrap();
    let usd_row = report
        .rows
        .iter()
        .find(|r| r.account_id == "acc-usd")
        .unwrap();
    assert_eq!(eur_row.currency, "EUR");
    assert_eq!(usd_row.currency, "USD");
    assert_eq!(
        usd_row.before, 100_000_000,
        "no conversion applied to the row's own value"
    );
}

// ── PMV-040 / PMV-041 — portfolio total, derived from the totals ───────

// PMV-041 — the total's movement is derived from the two converted totals,
// never by combining the per-account proportions. Here the naive average
// of the two row percentages (+100% and -75%) is -87.5%; the total-based
// figure is a different number, proving the totals — not the row
// percentages — feed the calculation.
#[test]
fn total_movement_pct_is_derived_from_the_totals_not_from_row_percentages() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "system-cash-eur".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Cash,
        },
    );
    snapshot
        .rates
        .insert(("EUR".to_string(), "EUR".to_string()), 1_000_000);

    let baseline = PriceMovementBaseline {
        accounts: vec![
            account("acc-1", "Alpha", "EUR"),
            account("acc-2", "Beta", "EUR"),
        ],
        holdings_by_account: HashMap::from([
            ("acc-1".to_string(), vec![]), // no holdings → after = 0 (row pct = -100%)
            (
                "acc-2".to_string(),
                vec![holding("system-cash-eur", 50_000_000)],
            ), // after = 50M (row pct = -75%)
        ]),
        snapshot,
        before_by_account: HashMap::from([
            ("acc-1".to_string(), 100_000_000),
            ("acc-2".to_string(), 200_000_000),
        ]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    assert_eq!(report.total_currency, "EUR");
    assert_eq!(report.total_before, 300_000_000);
    assert_eq!(report.total_after, 50_000_000);
    let naive_row_average = -87_500_000; // (-100% + -75%) / 2, NOT the expected result
    assert_ne!(
        report.total_movement_pct,
        Some(naive_row_average),
        "the total percentage must not equal the naive average of the row percentages"
    );
    // (50M − 300M) × 100_000_000 / 300M, truncated toward zero.
    assert_eq!(report.total_movement_pct, Some(-83_333_333));
}

// PMV-044 — no portfolio proportion when the earlier total is zero or negative.
#[test]
fn total_movement_pct_is_none_when_total_before_is_not_positive() {
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([("acc-1".to_string(), vec![])]),
        snapshot: empty_snapshot(),
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    assert_eq!(report.total_before, 0);
    assert_eq!(report.total_movement_pct, None);
}

// PMV-045 — an unmoved portfolio total carries no proportion, even though
// individual accounts moved in opposite directions that cancel out; the
// per-account entries still carry their own movement.
#[test]
fn total_movement_pct_is_none_when_totals_are_equal_despite_offsetting_row_movements() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "system-cash-eur".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Cash,
        },
    );
    snapshot
        .rates
        .insert(("EUR".to_string(), "EUR".to_string()), 1_000_000);

    let baseline = PriceMovementBaseline {
        accounts: vec![
            account("acc-1", "Alpha", "EUR"),
            account("acc-2", "Beta", "EUR"),
        ],
        holdings_by_account: HashMap::from([
            (
                "acc-1".to_string(),
                vec![holding("system-cash-eur", 150_000_000)],
            ), // +50%
            (
                "acc-2".to_string(),
                vec![holding("system-cash-eur", 100_000_000)],
            ), // -33.33%
        ]),
        snapshot,
        before_by_account: HashMap::from([
            ("acc-1".to_string(), 100_000_000),
            ("acc-2".to_string(), 150_000_000),
        ]),
        observed_from: None,
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    assert_eq!(report.total_before, 250_000_000);
    assert_eq!(report.total_after, 250_000_000);
    assert_eq!(
        report.total_movement_pct, None,
        "equal totals report no portfolio proportion"
    );
    assert_eq!(
        report
            .rows
            .iter()
            .find(|r| r.account_id == "acc-1")
            .unwrap()
            .movement_pct,
        Some(50_000_000)
    );
    assert!(report
        .rows
        .iter()
        .find(|r| r.account_id == "acc-2")
        .unwrap()
        .movement_pct
        .is_some());
}

// ── PMV-050 / PMV-051 / PMV-052 — observation dates ─────────────────────

// PMV-030 / PFL-050 — a price this refresh wrote for an asset no account of the report
// holds (another profile's) gives the report no later date.
#[test]
fn a_price_of_an_asset_the_report_does_not_hold_gives_no_later_date() {
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([("acc-1".to_string(), vec![])]),
        snapshot: empty_snapshot(),
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        observed_from: Some("2026-09-05".to_string()),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let fetched = HashMap::from([(
        "asset-9".to_string(),
        price("asset-9", "2026-09-11", 100_000_000),
    )]);
    let report = build_report(baseline, &fetched, &HashSet::new());
    assert_eq!(report.observed_to, None);
}

// PMV-050 — the dates are read of the active holdings: a refreshed asset the account has sold
// out of gives no later date.
#[test]
fn pmv_050_a_closed_position_gives_no_later_date() {
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([("acc-1".to_string(), vec![holding("asset-1", 0)])]),
        snapshot: empty_snapshot(),
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        observed_from: Some("2026-09-05".to_string()),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let fetched = HashMap::from([(
        "asset-1".to_string(),
        price("asset-1", "2026-09-11", 100_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(report.observed_to, None);
}

// PMV-050 — both dates present when the fetch produced a date strictly
// later than what the portfolio carried before.
#[test]
fn both_dates_are_stated_when_the_fetch_produced_a_later_date() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-1".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-1", 1_000_000)],
        )]),
        snapshot,
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        observed_from: Some("2026-09-05".to_string()),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let fetched = HashMap::from([(
        "asset-1".to_string(),
        price("asset-1", "2026-09-11", 100_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(report.observed_from, Some("2026-09-05".to_string()));
    assert_eq!(report.observed_to, Some("2026-09-11".to_string()));
}

// PMV-051 — the refresh obtained a date, but not later than the one the
// portfolio already carried: only the single earlier date is shown. This
// says nothing about whether values moved (PMV-060 decides that).
#[test]
fn observed_to_is_absent_when_the_fetch_produced_no_later_date() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-1".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-1", 1_000_000)],
        )]),
        snapshot,
        // The portfolio's newest baseline observation is 2026-09-10 (from a
        // different asset than the one fetched below).
        observed_from: Some("2026-09-10".to_string()),
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    // asset-1 has no baseline price, so the overlay guard applies this fetched
    // entry — but its date (09-08) is not later than the portfolio's observed_from.
    let fetched = HashMap::from([(
        "asset-1".to_string(),
        price("asset-1", "2026-09-08", 100_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(report.observed_from, Some("2026-09-10".to_string()));
    assert_eq!(report.observed_to, None);
}

// PMV-052 (amended) — no prior price anywhere in scope: observed_from is
// absent, but a date the refresh DID produce is still stated.
#[test]
fn observed_to_is_stated_even_when_observed_from_is_absent() {
    let mut snapshot = empty_snapshot();
    snapshot.assets.insert(
        "asset-1".to_string(),
        AssetValuationFacts {
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
        },
    );
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([(
            "acc-1".to_string(),
            vec![holding("asset-1", 1_000_000)],
        )]),
        snapshot,
        observed_from: None,
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };
    let fetched = HashMap::from([(
        "asset-1".to_string(),
        price("asset-1", "2026-09-11", 100_000_000),
    )]);

    let report = build_report(baseline, &fetched, &HashSet::new());

    assert_eq!(report.observed_from, None);
    assert_eq!(report.observed_to, Some("2026-09-11".to_string()));
}

// PMV-052 — when neither the baseline nor the fetch carries any dated
// price, the report carries no date at all.
#[test]
fn no_dates_are_stated_when_neither_baseline_nor_fetch_carries_a_price() {
    let baseline = PriceMovementBaseline {
        accounts: vec![account("acc-1", "Alpha", "EUR")],
        holdings_by_account: HashMap::from([("acc-1".to_string(), vec![])]),
        snapshot: empty_snapshot(),
        observed_from: None,
        before_by_account: HashMap::from([("acc-1".to_string(), 0)]),
        rate_missing_accounts: HashSet::new(),
        reference: reference("EUR"),
    };

    let report = build_report(baseline, &HashMap::new(), &HashSet::new());

    assert_eq!(report.observed_from, None);
    assert_eq!(report.observed_to, None);
}
