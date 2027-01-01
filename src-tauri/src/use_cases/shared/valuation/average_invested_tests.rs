use super::*;
use crate::context::account::EntryDate;
use crate::context::account::Transaction;
use crate::context::asset::AssetPriceSource;
use crate::shared::domain::iso_date::day as iso_day;
use crate::use_cases::shared::valuation::test_fixtures::day;
use TransactionType::*;

const EURO: i64 = 1_000_000;

/// `cents` of euro in micros.
fn cents(cents: i64) -> i64 {
    cents * 10_000
}

/// A trade of Ardent in `account`: `units` in hundred-millionths, for `total` in all.
fn trade_in(
    account: &str,
    kind: TransactionType,
    date: &str,
    units: i64,
    unit_price: i64,
    total: i64,
) -> Transaction {
    Transaction::new(
        account.to_string(),
        "ardent".to_string(),
        kind,
        EntryDate::on_the_day(iso_day(date)),
        units,
        unit_price,
        MICRO as i64,
        0,
        total,
        None,
        None,
    )
    .expect("transaction")
}

/// A trade at 1.00 € a unit, of what `total` buys at that price.
fn trade(kind: TransactionType, date: &str, total: i64) -> Transaction {
    let units = (total as i128 * QUANTITY_UNIT / MICRO) as i64;
    trade_in("broker", kind, date, units, EURO, total)
}

/// Units worth `worth` at 1.00 €, given or taken for `total`.
fn trade_for(kind: TransactionType, date: &str, worth: i64, total: i64) -> Transaction {
    Transaction {
        total_amount: total,
        ..trade(kind, date, worth)
    }
}

/// Ardent, recorded at `price` since 2000.
fn at_price(price: i64) -> HashMap<String, PricedAsset> {
    let recorded = AssetPrice {
        asset_id: "ardent".to_string(),
        date: iso_day("2000-01-01"),
        price,
        source: AssetPriceSource::Manual,
    };
    unpriced_but(vec![recorded])
}

fn unpriced_but(prices: Vec<AssetPrice>) -> HashMap<String, PricedAsset> {
    HashMap::from([(
        "ardent".to_string(),
        PricedAsset {
            name: "Ardent".to_string(),
            currency: "EUR".to_string(),
            class: AssetClass::Stocks,
            prices,
        },
    )])
}

/// The percentage of a window opening after `start`, Ardent recorded at 1.00 €.
fn window(transactions: &[Transaction], start: (&str, i64), end: (&str, i64)) -> Option<i64> {
    let all: Vec<&Transaction> = transactions.iter().collect();
    holding_metric_for_span(
        &all,
        &at_price(EURO),
        &HashMap::new(),
        "EUR",
        ValuedSpan {
            start_value: start.1,
            end_value: end.1,
            period_start: day(start.0).tomorrow().expect("day"),
            period_end: day(end.0),
        },
    )
}

/// The average invested over a span opening on `start` with `start_value`.
fn average(
    transactions: &[Transaction],
    priced: &HashMap<String, PricedAsset>,
    start_value: i64,
    (start, end): (&str, &str),
) -> Option<i64> {
    let all: Vec<&Transaction> = transactions.iter().collect();
    PositionDays::read(&all, priced.get("ardent"), Transfers::MoveUnits)
        .invested(
            &position_flows(&all).trades,
            start_value,
            day(start),
            day(end),
        )
        .map(|invested| (invested.total / invested.days) as i64)
}

/// Dust worth 0.02 € since 2020, then two round trips in a week of March 2025.
fn two_round_trips() -> Vec<Transaction> {
    vec![
        trade(Purchase, "2020-01-02", cents(2)),
        trade(Purchase, "2025-03-03", 3_000 * EURO),
        trade_for(Sell, "2025-03-06", 3_000 * EURO, 2_930 * EURO),
        trade(Purchase, "2025-03-07", 3_000 * EURO),
        trade_for(Sell, "2025-03-09", 3_000 * EURO, 2_935 * EURO),
    ]
}

// ACD-S1 — two round trips in a week are read on what was invested; a window the dust alone
// fills reads its price.
#[test]
fn acd_s1_two_round_trips_in_a_week() {
    let trips = two_round_trips();
    let today = ("2026-12-22", cents(2));
    let five_years = window(&trips, ("2021-12-22", cents(2)), today);
    let one_year = window(&trips, ("2025-12-22", cents(2)), today);
    assert_eq!(five_years, Some(-4_500_000));
    assert_eq!(one_year, Some(0));
}

// ACD-S2 / PRF-083A — a line held all through the window keeps its figure.
#[test]
fn acd_s2_a_line_held_all_year() {
    let held = [
        trade(Purchase, "2024-05-02", 1_000 * EURO),
        trade(Purchase, "2026-07-02", 1_200 * EURO),
    ];
    let year = window(
        &held,
        ("2025-12-31", 1_000 * EURO),
        ("2026-12-31", 2_600 * EURO),
    );
    assert_eq!(year, Some(25_000_000));
}

// ACD-S4 / PRF-083C / PRF-083E — in and out on the same day counts as one day, for what came
// in, the span's first day too.
#[test]
fn acd_s4_bought_and_sold_the_same_day() {
    for bought_on in ["2026-04-01", "2025-12-23"] {
        let trip = [
            trade(Purchase, "2020-01-02", cents(2)),
            trade(Purchase, bought_on, 2_000 * EURO),
            trade_for(Sell, bought_on, 2_000 * EURO, 1_980 * EURO),
        ];
        let year = window(&trip, ("2025-12-22", cents(2)), ("2026-12-22", cents(2)));
        assert_eq!(year, Some(-1_000_000), "{bought_on}");
    }
}

/// Ardent held for `first` since 2015, then bought for 10 000.00 € one year ago: its return
/// over five years, 1 000.00 € gained.
fn a_small_line_then_a_large_purchase(first: i64) -> Option<i64> {
    let held = [
        trade(Purchase, "2015-01-02", first),
        trade(Purchase, "2025-12-22", 10_000 * EURO),
    ];
    window(
        &held,
        ("2021-12-22", first),
        ("2026-12-22", first + 11_000 * EURO),
    )
}

// ACD-S5 / PRF-083D — under 1 % of the largest value, the years before a large purchase do
// not count.
#[test]
fn acd_s5_a_small_line_then_a_large_purchase() {
    let return_of = a_small_line_then_a_large_purchase(50 * EURO);
    assert_eq!(return_of, Some(10_000_000));
}

// ACD-S6 / PRF-083B — above 1 %, they do.
#[test]
fn acd_s6_a_small_line_just_above_the_limit() {
    let return_of = a_small_line_then_a_large_purchase(110 * EURO).expect("a figure");
    assert!((47_000_000..48_000_000).contains(&return_of), "{return_of}");
}

// PRF-083B — a fall of its price alone never makes a position dust, and one whose units leave
// becomes dust that day.
#[test]
fn prf_083b_only_units_that_leave_make_a_position_dust() {
    let mut fallen = at_price(100 * EURO);
    if let Some(ardent) = fallen.get_mut("ardent") {
        ardent.prices.push(AssetPrice {
            asset_id: "ardent".to_string(),
            date: iso_day("2024-03-01"),
            price: cents(10),
            source: AssetPriceSource::Manual,
        });
    }
    let bought = trade_in(
        "broker",
        Purchase,
        "2024-01-01",
        10 * QUANTITY_UNIT as i64,
        100 * EURO,
        1_000 * EURO,
    );
    let dividend = trade_in("broker", Dividend, "2024-06-01", 1, EURO, EURO);
    let span = ("2024-01-01", "2024-12-31");
    let held = average(&[bought.clone(), dividend], &fallen, 0, span);
    assert_eq!(held, Some(1_000 * EURO));

    // 366 days of 2024: 1 000 until 1 June, nothing counted after.
    let sold = trade_in(
        "broker",
        Sell,
        "2024-06-01",
        9 * QUANTITY_UNIT as i64,
        cents(10),
        cents(90),
    );
    let left = average(&[bought, sold], &fallen, 0, span);
    assert_eq!(left, Some(1_000 * EURO));
}

// PRF-083C — with no recorded price, the latest trade's gives the value, rescaled by a split;
// with neither, the position is no dust.
#[test]
fn prf_083c_the_value_is_read_at_the_latest_trade_without_a_recorded_price() {
    let none = unpriced_but(Vec::new());
    let span = ("2024-01-01", "2024-12-31");
    let units = |count: i64| count * QUANTITY_UNIT as i64;
    let bought = trade_in(
        "broker",
        Purchase,
        "2024-01-01",
        units(10),
        100 * EURO,
        1_000 * EURO,
    );
    // Ten times the units, each worth a tenth; all but one of the hundred are sold.
    let split = trade_in("broker", Split, "2024-02-01", 10 * EURO, 0, EURO);
    let sold = trade_in(
        "broker",
        Sell,
        "2024-02-01",
        units(99),
        10 * EURO,
        990 * EURO,
    );
    let one_left = average(&[bought, split, sold], &none, 0, span).expect("an average");
    // The one left is worth 1 % of them: its days count, for the 10 € still in it.
    assert!((94 * EURO..95 * EURO).contains(&one_left), "{one_left}");

    let given = trade_in("broker", FreeShares, "2023-05-01", units(1), 0, EURO);
    let unread = average(&[given], &none, 500 * EURO, span);
    assert_eq!(unread, Some(500 * EURO));
}

// PRF-083A — over a span of one day, the average is the value at its start.
#[test]
fn prf_083a_a_span_of_one_day_reads_its_start() {
    let bought = [trade(Purchase, "2024-01-01", 1_000 * EURO)];
    let one_day = ("2024-01-01", "2024-01-01");
    assert_eq!(average(&bought, &at_price(EURO), 0, one_day), None);
    let started = average(&[], &at_price(EURO), 300 * EURO, one_day);
    assert_eq!(started, Some(300 * EURO));
}

// PRF-083E — a span of one day, nothing held at its start: what came in and out that day counts
// as one day, for its inflows.
#[test]
fn prf_083e_a_span_of_one_day_reads_what_came_in_and_out() {
    let in_and_out = [
        trade(Purchase, "2024-01-01", 1_000 * EURO),
        trade(Sell, "2024-01-01", 1_000 * EURO),
    ];
    let one_day = ("2024-01-01", "2024-01-01");
    assert_eq!(
        average(&in_and_out, &at_price(EURO), 0, one_day),
        Some(1_000 * EURO)
    );
}

// GPF-031 / TRF-028 — across accounts, a split rescales each account's units once, and a
// transfer between two of them neither brings units in nor takes them out.
#[test]
fn gpf_031_the_position_of_several_accounts_is_read_as_one() {
    let units = |count: i64| count * QUANTITY_UNIT as i64;
    let bought =
        |account: &str| trade_in(account, Purchase, "2024-01-01", units(10), EURO, 10 * EURO);
    let split = |account: &str| trade_in(account, Split, "2024-02-01", 2 * EURO, 0, EURO);
    let all = [
        bought("bank"),
        bought("broker"),
        split("bank"),
        split("broker"),
        trade_in(
            "bank",
            TransferOut,
            "2024-03-01",
            units(20),
            EURO,
            10 * EURO,
        ),
        trade_in(
            "broker",
            TransferIn,
            "2024-03-01",
            units(20),
            EURO,
            10 * EURO,
        ),
    ];
    let all: Vec<&Transaction> = all.iter().collect();
    let position = PositionDays::read(&all, None, Transfers::StayInside);
    let last = position.days.last().expect("a day");
    assert_eq!(last.quantity, 40 * QUANTITY_UNIT);
    assert_eq!(last.brought_in, None);
    assert!(!last.units_left);
}

// PRF-083C / GPF-031 — an account sold out before a split records none: another account's
// split rescales the price it traded at.
#[test]
fn prf_083c_a_split_rescales_the_price_of_an_account_sold_out_before_it() {
    let units = QUANTITY_UNIT as i64;
    let all = [
        trade_in("bank", OpeningBalance, "2024-01-01", units, EURO, EURO),
        trade_in(
            "broker",
            Purchase,
            "2024-01-02",
            units,
            10 * EURO,
            10 * EURO,
        ),
        trade_in("broker", Sell, "2024-01-03", units, 10 * EURO, 10 * EURO),
        trade_in("bank", Split, "2024-02-01", 10 * EURO, 0, EURO),
        trade_in("third", Split, "2024-02-01", 10 * EURO, 0, EURO),
    ];
    let all: Vec<&Transaction> = all.iter().collect();
    let position = PositionDays::read(&all, None, Transfers::StayInside);
    let last = position.days.last().expect("a day");
    assert_eq!(last.quantity, 10 * QUANTITY_UNIT);
    assert_eq!(last.trade_price, Some(EURO));
}

// PRF-083C — an opening balance's price is a cost in the account's currency, no trade's.
#[test]
fn prf_083c_an_opening_balance_gives_no_price() {
    let units = QUANTITY_UNIT as i64;
    let opened = trade_in("broker", OpeningBalance, "2024-01-01", units, 62, 62);
    let position = PositionDays::read(&[&opened], None, Transfers::MoveUnits);
    assert_eq!(position.days[0].trade_price, None);
}

// PRF-083B / SHX-020A — a spin-off takes no unit out: a position its price alone made small
// still counts.
#[test]
fn prf_083b_a_spin_off_makes_no_position_dust() {
    let bought = trade(Purchase, "2024-01-01", 1_000 * EURO);
    let given = Transaction {
        transaction_type: ShareExchangeGiven,
        quantity: 0,
        ..trade(Sell, "2024-06-01", EURO)
    };
    let position = PositionDays::read(&[&bought, &given], None, Transfers::MoveUnits);
    assert!(!position.days[1].units_left);
}

// PRF-083D — a new start takes the inflows less the outflows of its day; free shares, no
// inflow, make none.
#[test]
fn prf_083d_a_new_start_counts_the_net_of_its_day() {
    let dust = trade(Purchase, "2023-01-02", cents(2));
    let bought = trade(Purchase, "2024-07-01", 3_000 * EURO);
    let sold = trade(Sell, "2024-07-01", 1_000 * EURO);
    let span = ("2024-01-01", "2024-12-31");
    let restarted = average(
        &[dust.clone(), bought, sold],
        &at_price(EURO),
        cents(2),
        span,
    );
    assert_eq!(restarted, Some(2_000 * EURO));

    let given = trade(FreeShares, "2024-07-01", 3_000 * EURO);
    assert_eq!(
        average(&[dust, given], &at_price(EURO), cents(2), span),
        None
    );
}
