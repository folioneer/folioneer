//! The drafts checked as they are typed (TRX-062, TRX-066, SPL-062, TDI-030, DIV-040): what
//! recording them would store, or the first problem, with nothing written.
//!
//! Exercises the full stack: `SplitUseCase`, the services as the application builds
//! them, a real in-memory database. The portfolio is invented data.

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{AccountError, EnteredAmount, StockSplitPosition};
use folioneer_lib::core::cash::system_cash_asset_id;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::transaction::shared::{SplitSize, TransactionDraftError};
use folioneer_lib::use_cases::transaction::split::{
    SplitUseCase, StockSplitDraft, StockSplitPreview,
};
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use folioneer_lib::use_cases::transaction::trade::{
    DraftKind, OpeningBalanceDraft, OpeningBalancePreview, TradeUseCase, TransactionDraft,
    TransactionPreview,
};
use portfolio::Portfolio;

const M: i64 = 1_000_000;
/// The account, in euros, and the asset, in dollars, a draft names: `Desk` puts their ids in.
const ACCOUNT: &str = "the account";
const ASSET: &str = "the asset";
/// An asset in the account's currency.
const EURO_ASSET: &str = "the euro asset";

/// A person typing drafts over one account.
struct Desk {
    p: Portfolio,
    checks: TradeUseCase,
    splits: SplitUseCase,
    ids: [(&'static str, String); 3],
}

/// The account's ledger on the asset is `entries` — (date, micro-units, unit price): an opening
/// balance for units above zero, a sale for units below.
async fn desk(entries: &[(&str, i64, i64)]) -> Desk {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let asset = p.stock("ACM", "USD").await;
    let euro_asset = p.stock("BLT", "EUR").await;
    let (checks, splits) = (p.trade(), p.splits());
    for &(date, units, price) in entries {
        let date = EntryDate::on_the_day(date.parse().expect("a date written YYYY-MM-DD"));
        if units > 0 {
            let cost = units * price / M;
            checks
                .open_holding(
                    &account,
                    asset.clone(),
                    date,
                    from_surface(units),
                    cost,
                    Some(1_000_000),
                )
                .await
                .expect("opening");
        } else {
            let sold = from_surface(-units);
            checks
                .sell_holding(
                    &account,
                    TradeFigures {
                        asset_id: asset.clone(),
                        date,
                        quantity: sold,
                        unit_price: price,
                        exchange_rate: Some(M),
                        fees: 0,
                        total_amount: None,
                        note: None,
                    },
                )
                .await
                .expect("sale");
        }
    }
    Desk {
        p,
        checks,
        splits,
        ids: [(ACCOUNT, account), (ASSET, asset), (EURO_ASSET, euro_asset)],
    }
}

impl Desk {
    fn id(&self, named: &str) -> String {
        let known = self.ids.iter().find(|(name, _)| *name == named);
        known.map_or(named.to_string(), |(_, id)| id.clone())
    }

    async fn check(
        &self,
        mut draft: TransactionDraft,
    ) -> Result<TransactionPreview, TransactionDraftError> {
        draft.account_id = self.id(&draft.account_id);
        draft.asset_id = self.id(&draft.asset_id);
        self.checks.validate_draft(draft).await
    }

    async fn check_split(
        &self,
        mut draft: StockSplitDraft,
    ) -> Result<StockSplitPreview, TransactionDraftError> {
        draft.account_id = self.id(&draft.account_id);
        draft.asset_id = self.id(&draft.asset_id);
        self.splits.validate_stock_split_draft(draft).await
    }

    /// The asset has a price every time it matters: long before the drafts' date, the day before
    /// it, and on the date itself, which must not be used.
    async fn priced(self, price: f64) -> Self {
        let asset = self.id(ASSET);
        for (date, price) in [
            ("2025-12-01", 7.0),
            ("2026-01-01", price),
            ("2026-01-02", 9.0),
        ] {
            self.p.priced(&asset, date, price).await;
        }
        self
    }
}

/// `held` micro-units bought at 40 before any draft's date.
async fn holding(held: i64) -> Desk {
    desk(&[("2025-01-01", held, 40 * M)]).await
}

fn draft(kind: DraftKind) -> TransactionDraft {
    TransactionDraft {
        kind,
        account_id: ACCOUNT.into(),
        asset_id: ASSET.into(),
        date: "2026-01-02".into(),
        quantity: from_surface(2 * M),
        currency: None,
        entered: EnteredAmount::UnitPrice {
            unit_price: 50 * M,
            exchange_rate: M,
            fees: 0,
        },
        correcting: None,
    }
}

fn split_draft(size: SplitSize) -> StockSplitDraft {
    StockSplitDraft {
        account_id: ACCOUNT.into(),
        asset_id: ASSET.into(),
        date: "2026-01-02".into(),
        size,
        correcting: None,
    }
}

/// The code a check is refused with, or "ok".
fn code<T>(result: Result<T, TransactionDraftError>) -> String {
    match result {
        Ok(_) => "ok".into(),
        Err(error) => serde_json::to_value(&error).expect("serialize")["code"]
            .as_str()
            .expect("code")
            .to_string(),
    }
}

/// 4 units at an average of 30, before the splits' date.
const FOUR_HELD: [(&str, i64, i64); 1] = [("2025-01-01", 4 * M, 30 * M)];

// SPL-062 — a ratio becomes the factor recording stores, the position is the core's
// preview, and the latest price is carried across the split — each rounded once.
#[tokio::test]
async fn spl_062_a_split_draft_previews_factor_position_and_price() {
    let ratio = |new, old| SplitSize::Ratio {
        new: Some(new),
        old: Some(old),
    };
    let priced = desk(&FOUR_HELD).await.priced(100.0).await;
    let preview = priced.check_split(split_draft(ratio(3, 2))).await;
    let preview = preview.expect("valid");
    assert_eq!(preview.factor, 1_500_000);
    let position = StockSplitPosition {
        old_quantity: from_surface(4 * M),
        old_average_price: 30 * M,
        new_quantity: from_surface(6 * M),
        new_average_price: 20 * M,
    };
    assert_eq!(preview.position, Some(position));
    // 100 / 1.5 = 66.666666…, rounded at the last micro.
    assert_eq!(preview.price_after_split, Some(66_666_667));

    // 1 for 3 does not divide: the factor rounds at the micro (SPL-061).
    let unpriced = desk(&FOUR_HELD).await;
    let preview = unpriced.check_split(split_draft(ratio(1, 3))).await;
    let preview = preview.expect("valid");
    assert_eq!(preview.factor, 333_333);
    assert_eq!(preview.price_after_split, None);
}

// SPL-062 — the first problem is reported as recording would: a date not entered, a
// ratio not typed yet or not positive, and what the account refuses.
#[tokio::test]
async fn spl_062_a_split_draft_reports_its_first_problem() {
    let four = desk(&FOUR_HELD).await;
    // The date is said before the ratio (#465).
    for size in [
        SplitSize::Factor { factor: 2 * M },
        SplitSize::Ratio {
            new: Some(0),
            old: Some(1),
        },
    ] {
        let mut undated = split_draft(size);
        undated.date = String::new();
        assert_eq!(code(four.check_split(undated).await), "DateMissing");
    }
    for (new, old) in [
        (None, Some(1)),
        (Some(2), None),
        (Some(0), Some(1)),
        (Some(1), Some(i64::MAX)),
        (Some(i64::MAX), Some(1)),
        (Some(2), Some(-1)),
    ] {
        let draft = split_draft(SplitSize::Ratio { new, old });
        let refused = code(four.check_split(draft).await);
        assert_eq!(refused, "SplitFactorNotPositive");
    }
    let tiny = desk(&[("2025-01-01", M / 1_000, 30 * M)]).await;
    let to_nothing = split_draft(SplitSize::Factor { factor: 1 });
    let refused = code(tiny.check_split(to_nothing).await);
    assert_eq!(refused, "SplitCollapsesPosition");
    // An account that does not exist is said after the ratio (#465), and before its position:
    // it holds nothing, and a check of the position first would say the position is closed.
    for (size, refusal) in [
        (
            SplitSize::Ratio {
                new: Some(0),
                old: Some(1),
            },
            "SplitFactorNotPositive",
        ),
        (SplitSize::Factor { factor: 2 * M }, "AccountNotFound"),
    ] {
        let mut elsewhere = split_draft(size);
        elsewhere.account_id = "no-such-account".into();
        assert_eq!(code(four.check_split(elsewhere).await), refusal);
    }
}

// SPL-012, FSD-011, FEE-011, INT-011 — an asset is held above a quantity of zero: never held or
// sold out, its split is refused; the smallest quantity is enough. Prices that cannot be read
// leave the check clean, without a price.
#[tokio::test]
async fn spl_012_a_split_draft_needs_a_position_held_today() {
    let double = || split_draft(SplitSize::Factor { factor: 2 * M });
    let sold_out = [
        ("2025-01-01", 4 * M, 30 * M),
        ("2026-02-01", -4 * M, 30 * M),
    ];
    for entries in [&[][..], &sold_out[..]] {
        let refused = desk(entries).await.check_split(double()).await;
        assert_eq!(code(refused), "ClosedPosition", "{entries:?}");
    }
    let least = desk(&[("2025-01-01", 1, 30 * M * M)]).await;
    assert_eq!(code(least.check_split(double()).await), "ok");

    let unreadable = desk(&FOUR_HELD).await.priced(100.0).await;
    unreadable.p.damaged("asset_prices").await;
    let preview = unreadable.check_split(double()).await.expect("valid");
    assert!(preview.position.is_some());
    assert_eq!(preview.price_after_split, None);
}

// SPL-063 — a split being corrected is checked on its date and factor alone: nothing is held,
// and nothing is said of it.
#[tokio::test]
async fn spl_063_a_corrected_split_is_checked_without_its_position() {
    let nothing_held = desk(&[]).await.priced(100.0).await;
    let mut draft = split_draft(SplitSize::Factor { factor: 2 * M });
    draft.correcting = Some("tx-1".into());
    let preview = nothing_held.check_split(draft.clone()).await;
    let preview = preview.expect("valid");
    assert_eq!((preview.factor, preview.position), (2 * M, None));
    assert_eq!(preview.price_after_split, Some(50 * M));

    draft.size = SplitSize::Factor { factor: M };
    let refused = nothing_held.check_split(draft).await;
    assert_eq!(code(refused), "SplitFactorIsOne");
}

// TDI-030 — a new sale previews the gain it would realize: its proceeds minus the
// average cost, as of its date, of the quantity sold — the figure recording computes.
#[tokio::test]
async fn tdi_030_a_sale_previews_the_gain_it_would_realize() {
    // 2 units sold at 50 with 1 of fees: proceeds 99; cost 2 × 40 = 80; gain 19.
    let mut sale = draft(DraftKind::Sell);
    sale.entered = EnteredAmount::UnitPrice {
        unit_price: 50 * M,
        exchange_rate: M,
        fees: M,
    };
    let preview = holding(5 * M).await.check(sale).await.expect("valid");
    assert_eq!(preview.total_amount, 99 * M);
    assert_eq!(preview.realized_pnl, Some(19 * M));

    // Sold under its cost, the gain is a loss.
    let mut cheap = draft(DraftKind::Sell);
    cheap.entered = EnteredAmount::UnitPrice {
        unit_price: 30 * M,
        exchange_rate: M,
        fees: 0,
    };
    let preview = holding(5 * M).await.check(cheap).await.expect("valid");
    assert_eq!(preview.realized_pnl, Some(-20 * M));
}

// SEL-032 — a backdated sale within what was held then that leaves a later sale short
// is refused as recording refuses it; one that leaves the later sale enough passes.
#[tokio::test]
async fn sel_032_a_backdated_draft_sale_leaving_a_later_one_short_is_refused() {
    for (later_sale, checked) in [(9 * M, "CascadingOversell"), (8 * M, "ok")] {
        let desk = desk(&[
            ("2025-12-01", 10 * M, 40 * M),
            ("2026-03-01", -later_sale, 60 * M),
        ])
        .await;
        assert_eq!(code(desk.check(draft(DraftKind::Sell)).await), checked);
    }
}

// TDI-031 / SEL-021 — a new sale is checked against the position of its date: nothing
// held then, less held then than is sold and a position that cannot be read are the
// draft's problem, and no gain is previewed. A purchase and a sale being corrected do
// not read the position.
#[tokio::test]
async fn tdi_031_no_gain_is_previewed_where_none_can_be_computed() {
    // Bought after the sale's date; 1 held then, 4 more after.
    let bought_after = [("2026-02-01", 5 * M, 40 * M)];
    let too_few_then = [("2025-12-01", M, 40 * M), ("2026-02-01", 4 * M, 40 * M)];
    for (entries, refusal) in [
        (&bought_after[..], "ClosedPosition"),
        (&too_few_then[..], "Oversell"),
    ] {
        let checked = desk(entries).await.check(draft(DraftKind::Sell)).await;
        assert_eq!(code(checked), refusal);
    }

    let unreadable = holding(5 * M).await;
    unreadable.p.damaged("transactions").await;
    unreadable.p.damaged("holdings").await;
    let checked = unreadable.check(draft(DraftKind::Sell)).await;
    assert_eq!(code(checked), "DatabaseError");
    let purchase = unreadable.check(draft(DraftKind::Purchase)).await;
    let purchase = purchase.expect("valid");
    assert_eq!(purchase.realized_pnl, None);
    let mut corrected = draft(DraftKind::Sell);
    corrected.correcting = Some("tx-1".into());
    let preview = unreadable.check(corrected).await;
    let preview = preview.expect("valid");
    assert_eq!(preview.realized_pnl, None);
}

// TDI-030 — the gain is computed on the position of the sale's date, not today's: a
// back-dated sale is set against the average cost of that day.
#[tokio::test]
async fn tdi_030_a_back_dated_sale_uses_the_position_of_its_date() {
    // Held 3 units at 25 on that day (5 today): 2 sold at 50 → 100 − 50 = 50.
    let desk = desk(&[
        ("2025-12-01", 3 * M, 25 * M),
        ("2026-02-01", 2 * M, 100 * M),
    ])
    .await;
    let preview = desk.check(draft(DraftKind::Sell)).await.expect("valid");
    assert_eq!(preview.realized_pnl, Some(50 * M));
}

// TRX-062 — a complete purchase previews what recording it would store.
#[tokio::test]
async fn trx_062_a_complete_purchase_previews_its_total() {
    let preview = desk(&[]).await.check(draft(DraftKind::Purchase)).await;
    assert_eq!(
        preview.expect("valid"),
        TransactionPreview {
            unit_price: 50 * M,
            total_amount: 100 * M,
            realized_pnl: None,
        }
    );
}

// TRX-062 — fields not filled yet come first, in form order.
#[tokio::test]
async fn trx_062_fields_not_filled_are_reported_in_order() {
    let mut d = draft(DraftKind::Purchase);
    d.account_id = " ".into();
    d.asset_id.clear();
    d.date.clear();
    assert_eq!(
        code(desk(&[]).await.check(d.clone()).await),
        "AccountMissing"
    );
    d.account_id = ACCOUNT.into();
    assert_eq!(code(desk(&[]).await.check(d.clone()).await), "AssetMissing");
    d.asset_id = ASSET.into();
    assert_eq!(code(desk(&[]).await.check(d).await), "DateMissing");
}

fn opening_balance(total_cost: Option<i64>) -> OpeningBalanceDraft {
    OpeningBalanceDraft {
        account_id: ACCOUNT.into(),
        asset_id: ASSET.into(),
        date: "2024-06-01".into(),
        quantity: 1_000_000,
        total_cost,
        exchange_rate: None,
    }
}

fn opening_code(result: Result<OpeningBalancePreview, TransactionDraftError>) -> String {
    match result {
        Ok(preview) if preview.zero_cost => "zero-cost".into(),
        Ok(_) => "ok".into(),
        Err(error) => serde_json::to_value(&error)
            .ok()
            .and_then(|value| value["code"].as_str().map(str::to_string))
            .unwrap_or_default(),
    }
}

// TRX-066 / TRX-065 — an opening balance draft that can be recorded is clean; a typed
// total cost of 0 is clean and flagged; a total cost not typed yet is not a 0.
#[tokio::test]
async fn trx_066_an_opening_balance_draft_flags_a_zero_cost() {
    let uc = desk(&[]).await.checks;
    let check = |draft: OpeningBalanceDraft| {
        let uc = &uc;
        async move { opening_code(uc.validate_opening_balance_draft(&draft).await) }
    };

    assert_eq!(check(opening_balance(Some(5_000_000))).await, "ok");
    assert_eq!(check(opening_balance(Some(0))).await, "zero-cost");
    assert_eq!(check(opening_balance(None)).await, "TotalCostMissing");
}

// TRX-066 — fields not filled come first, in form order; then the rejections recording
// would make, in its order (CSH-061, TRX-044, TRX-045, TRX-046).
#[tokio::test]
async fn trx_066_an_opening_balance_draft_reports_its_first_problem() {
    let uc = desk(&[]).await.checks;
    let check = |edit: &dyn Fn(&mut OpeningBalanceDraft)| {
        let mut draft = opening_balance(Some(5_000_000));
        edit(&mut draft);
        let uc = &uc;
        async move { opening_code(uc.validate_opening_balance_draft(&draft).await) }
    };

    assert_eq!(check(&|d| d.account_id.clear()).await, "AccountMissing");
    assert_eq!(check(&|d| d.asset_id = " ".into()).await, "AssetMissing");
    assert_eq!(check(&|d| d.date.clear()).await, "DateMissing");
    assert_eq!(
        check(&|d| d.asset_id = system_cash_asset_id("EUR")).await,
        "OpeningBalanceOnCashAsset"
    );
    assert_eq!(check(&|d| d.quantity = 0).await, "QuantityNotPositive");
    assert_eq!(
        check(&|d| d.total_cost = Some(-1)).await,
        "InvalidTotalCost"
    );
    assert_eq!(
        check(&|d| d.date = "2999-01-01".into()).await,
        "DateInFuture"
    );
    assert_eq!(
        check(&|d| {
            d.quantity = 0;
            d.total_cost = Some(-1);
            d.date = "2999-01-01".into();
        })
        .await,
        "QuantityNotPositive"
    );
    assert_eq!(
        check(&|d| {
            d.asset_id = system_cash_asset_id("EUR");
            d.quantity = 0;
        })
        .await,
        "OpeningBalanceOnCashAsset"
    );
    assert_eq!(
        check(&|d| {
            d.total_cost = Some(-1);
            d.date = "2999-01-01".into();
        })
        .await,
        "InvalidTotalCost"
    );
}

// DIV-022A (#734) — the draft of a dividend whose asset and account share a currency
// reports a rate other than one as the correction would refuse it, and takes a rate of one.
#[tokio::test]
async fn div_022a_a_dividend_draft_within_one_currency_takes_a_rate_of_one() {
    let dividend = |exchange_rate: i64| {
        let mut d = draft(DraftKind::Dividend);
        d.asset_id = EURO_ASSET.into();
        d.entered = EnteredAmount::UnitPrice {
            unit_price: M,
            exchange_rate,
            fees: 0,
        };
        d
    };
    assert_eq!(
        code(desk(&[]).await.check(dividend(1_085_000)).await),
        "ExchangeRateNotOne"
    );
    assert_eq!(code(desk(&[]).await.check(dividend(M)).await), "ok");
}

// TRX-062 / DIV-040 — a corrected dividend totals its amount at the exchange rate,
// rounded down, whatever its unit price and fees.
#[tokio::test]
async fn div_040_a_dividend_correction_draft_totals_amount_times_rate() {
    let dividend = |quantity: i64, unit_price: i64, exchange_rate: i64, fees: i64| {
        let mut d = draft(DraftKind::Dividend);
        d.currency = Some("USD".into());
        d.quantity = quantity;
        d.entered = EnteredAmount::UnitPrice {
            unit_price,
            exchange_rate,
            fees,
        };
        d
    };
    let total = |d: TransactionDraft| async move {
        desk(&[])
            .await
            .check(d)
            .await
            .map(|preview| preview.total_amount)
    };

    assert_eq!(
        total(dividend(12_500_000, 3_000_000, 1_100_000, 0))
            .await
            .ok(),
        Some(13_750_000)
    );
    // A dividend has no typed total: one sent is ignored, the amount and the rate decide.
    let mut by_total = dividend(12_500_000, 0, 0, 0);
    by_total.entered = EnteredAmount::Total {
        total: 99_000_000,
        exchange_rate: 1_100_000,
        fees: 0,
    };
    assert_eq!(total(by_total).await.ok(), Some(13_750_000));
    // 3.333333 × 1.1 = 3.6666663: the seventh decimal is dropped.
    assert_eq!(
        total(dividend(3_333_333, 1_000_000, 1_100_000, 0))
            .await
            .ok(),
        Some(3_666_666)
    );
}

// TRX-062 / ROC-030 — a corrected return of capital's draft gives the cash it would credit,
// its total received at its rate, rounded down, and is refused as recording refuses it.
#[tokio::test]
async fn roc_030_a_return_of_capital_correction_draft_gives_the_cash_credited() {
    let paid_back = |quantity: i64, exchange_rate: i64| {
        let mut d = draft(DraftKind::ReturnOfCapital);
        d.currency = Some("USD".into());
        d.quantity = quantity;
        d.entered = EnteredAmount::UnitPrice {
            unit_price: 0,
            exchange_rate,
            fees: 0,
        };
        d
    };
    let checked = |d: TransactionDraft| async move { desk(&[]).await.check(d).await };

    let credited = checked(paid_back(45 * M, 920_000)).await;
    assert_eq!(
        credited.map(|preview| preview.total_amount).ok(),
        Some(41_400_000)
    );
    // 3.333333 × 1.1 = 3.6666663: the seventh decimal is dropped.
    let rounded = checked(paid_back(3_333_333, 1_100_000)).await;
    assert_eq!(
        rounded.map(|preview| preview.total_amount).ok(),
        Some(3_666_666)
    );
    for (d, refused) in [
        (paid_back(0, 920_000), "AmountNotPositive"),
        (paid_back(45 * M, 0), "ExchangeRateNotPositive"),
        (paid_back(i64::MAX, 920_000), "AmountOutOfRange"),
    ] {
        assert_eq!(code(checked(d).await), refused);
    }
    let mut future = paid_back(45 * M, 920_000);
    future.date = "2999-01-01".into();
    assert_eq!(code(checked(future).await), "DateInFuture");
    // ROC-010 — a total in the account's currency is credited as it is, and takes no rate.
    let mut in_the_accounts = paid_back(45 * M, 0);
    in_the_accounts.currency = Some("EUR".into());
    let in_the_accounts = checked(in_the_accounts).await;
    assert_eq!(
        in_the_accounts.map(|preview| preview.total_amount).ok(),
        Some(45 * M)
    );
    // TRX-015 — within one currency the rate is one.
    let mut one_currency = paid_back(45 * M, 920_000);
    one_currency.asset_id = EURO_ASSET.into();
    one_currency.currency = Some("EUR".into());
    assert_eq!(code(checked(one_currency).await), "ExchangeRateNotOne");
}

// TRX-062 / DIV-040 / ROC-030 — a corrected dividend, or return of capital, is refused as
// recording it would be: its currency first (DIV-029), then its amount, its rate, its date and
// its total.
#[tokio::test]
async fn trx_062_a_payment_draft_reports_what_recording_would() {
    let entered = |exchange_rate: i64| EnteredAmount::UnitPrice {
        unit_price: 0,
        exchange_rate,
        fees: 0,
    };
    let (dollars, euros) = (Some("USD"), Some("EUR"));
    for kind in [DraftKind::Dividend, DraftKind::ReturnOfCapital] {
        for (currency, amount, rate, date, expected) in [
            (None, 12 * M, M, "2026-01-02", "PaymentCurrencyMissing"),
            (
                Some("GBP"),
                12 * M,
                M,
                "2026-01-02",
                "PaymentCurrencyNeither",
            ),
            (euros, 12 * M, M, "2026-01-02", "PaymentTakesNoRate"),
            (euros, 12 * M, 0, "2026-01-02", "ok"),
            (dollars, 12 * M, 0, "2026-01-02", "ExchangeRateNotPositive"),
            (dollars, 0, M, "2026-01-02", "AmountNotPositive"),
            (dollars, i64::MAX, M, "2026-01-02", "AmountOutOfRange"),
            (dollars, 12 * M, M, "2999-01-01", "DateInFuture"),
            // One micro-unit at a rate of one micro-unit rounds down to nothing.
            (dollars, 1, 1, "2026-01-02", "TotalAmountNotPositive"),
        ] {
            let mut d = draft(kind);
            d.currency = currency.map(str::to_string);
            d.quantity = amount;
            d.date = date.into();
            d.entered = entered(rate);
            let checked = desk(&[]).await.check(d).await;
            assert_eq!(code(checked), expected, "{kind:?} {currency:?} {rate}");
        }
    }
}

// CSH-062 — a draft on the cash line is refused as recording it would be, a purchase
// and a sale alike.
#[tokio::test]
async fn csh_062_a_draft_on_the_cash_line_is_refused() {
    for kind in [DraftKind::Purchase, DraftKind::Sell] {
        let mut d = draft(kind);
        d.asset_id = system_cash_asset_id("EUR");
        assert_eq!(
            code(holding(1_000_000).await.check(d).await),
            "TradeOnCashAsset"
        );
    }
}

// TRX-062 / SEL-022 — a sale above the quantity held is refused with both figures.
#[tokio::test]
async fn trx_062_a_sale_above_the_holding_is_an_oversell() {
    let result = holding(M + M / 2).await.check(draft(DraftKind::Sell)).await;
    match result {
        Err(TransactionDraftError::Account(AccountError::Oversell {
            available,
            requested,
        })) => assert_eq!((available, requested), (150_000_000, 200_000_000)),
        other => panic!("expected an oversell, got {other:?}"),
    }
    assert_eq!(
        code(desk(&[]).await.check(draft(DraftKind::Sell)).await),
        "ClosedPosition"
    );
    assert_eq!(
        code(holding(2 * M).await.check(draft(DraftKind::Sell)).await),
        "ok"
    );
}

// TRX-062 / SEL-030 — a corrected sale is not checked for oversell here.
#[tokio::test]
async fn trx_062_a_corrected_sale_skips_the_oversell_check() {
    let mut d = draft(DraftKind::Sell);
    d.correcting = Some("tx-1".into());
    assert_eq!(code(desk(&[]).await.check(d).await), "ok");
}

// TRX-062 — a figure the account domain rejects comes back with the recording code.
#[tokio::test]
async fn trx_062_a_rejected_figure_keeps_the_recording_code() {
    let mut d = draft(DraftKind::Purchase);
    d.quantity = 0;
    assert_eq!(code(desk(&[]).await.check(d).await), "QuantityNotPositive");
}

// TRX-062 / TRX-015 — in the account's currency a new trade's rate other than one is refused
// after its quantity, its fees and a rate of 0, and before its total; a correction keeps the
// rate recorded.
#[tokio::test]
async fn trx_062_a_new_trade_in_the_accounts_currency_takes_a_rate_of_one() {
    let desk = desk(&[]).await;
    let typed = |quantity, exchange_rate, fees| TransactionDraft {
        asset_id: EURO_ASSET.to_string(),
        quantity: from_surface(quantity),
        entered: EnteredAmount::Total {
            total: 0,
            exchange_rate,
            fees,
        },
        ..draft(DraftKind::Purchase)
    };
    for (draft, refusal) in [
        (typed(0, 900_000, -1), "QuantityNotPositive"),
        (typed(M, 900_000, -1), "FeesNegative"),
        (typed(M, 0, 0), "ExchangeRateNotPositive"),
        (typed(M, 900_000, 0), "ExchangeRateNotOne"),
        (typed(M, M, 0), "TotalAmountNotPositive"),
    ] {
        assert_eq!(code(desk.check(draft).await), refusal);
    }
    let corrected = TransactionDraft {
        entered: EnteredAmount::UnitPrice {
            unit_price: 100 * M,
            exchange_rate: 900_000,
            fees: 0,
        },
        correcting: Some("tx".to_string()),
        ..typed(M, 0, 0)
    };
    let preview = desk.check(corrected).await.expect("previewed");
    assert_eq!(preview.total_amount, 90 * M);
}
