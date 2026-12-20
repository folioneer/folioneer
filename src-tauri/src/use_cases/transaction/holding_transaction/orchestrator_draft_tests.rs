use super::*;
use crate::context::account::{Holding, MockAccountServiceContract, RecordingPreview};
use crate::context::asset::MockAssetServiceContract;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

const M: i64 = 1_000_000;

fn draft(kind: DraftKind) -> TransactionDraft {
    TransactionDraft {
        kind,
        account_id: "acc-1".into(),
        asset_id: "asset-1".into(),
        date: "2026-01-02".into(),
        quantity: crate::shared::domain::quantity::from_surface(2 * M),
        entered: EnteredAmount::UnitPrice {
            unit_price: 50 * M,
            exchange_rate: M,
            fees: 0,
        },
        correcting: None,
    }
}

/// An account whose asset-1 ledger is `entries` — (date, units, unit price): an opening
/// balance for units above zero, a sale for units below.
fn ledger(entries: &[(&str, i64, i64)]) -> crate::context::account::Account {
    let mut account =
        crate::context::account::Account::new("Account".into(), String::new(), "EUR".into(), false)
            .expect("account");
    for &(date, units, price) in entries {
        if units > 0 {
            account
                .open_holding(
                    "asset-1".into(),
                    day(date),
                    from_surface(units),
                    units / M * price,
                )
                .expect("opening");
        } else {
            account
                .sell_holding(
                    "asset-1".into(),
                    day(date),
                    from_surface(-units),
                    price,
                    M,
                    0,
                    None,
                    None,
                )
                .expect("sale");
        }
    }
    account
}

/// A use case whose recording runs on `ledger` in memory, as the service's does — or
/// fails to read it — called `reads` times when given.
fn ledger_use_case(
    entries: Result<Vec<(&'static str, i64, i64)>, AccountError>,
    reads: Option<usize>,
) -> HoldingTransactionUseCase {
    let mut account = MockAccountServiceContract::new();
    let previews = account.expect_preview_recording();
    if let Some(reads) = reads {
        previews.times(reads);
    }
    previews.returning(move |_, op| {
        let mut account = ledger(&entries.clone()?);
        let RecordingOp::Sell(t) = op else {
            panic!("only a sale is previewed here")
        };
        let transaction = account
            .sell_holding(
                t.asset_id,
                t.date,
                t.quantity,
                t.unit_price,
                t.exchange_rate,
                t.fees,
                t.total_amount,
                t.note,
            )
            .map_err(|e| e.downcast::<AccountError>().expect("an account refusal"))?
            .clone();
        Ok(RecordingPreview {
            transaction,
            before: vec![],
            after: vec![],
        })
    });
    // DIV-022A — a dividend's draft reads its account (in EUR) and its asset: in EUR when
    // its id says so, in USD otherwise, so every other rate is the dividend's own.
    expect_known_accounts(&mut account);
    let mut assets = MockAssetServiceContract::new();
    assets.expect_get_asset_by_id().returning(|asset_id| {
        use crate::context::asset::{Asset, AssetCategory, AssetClass, AssetKind};
        Ok(Some(Asset::restore(
            asset_id.to_string(),
            AssetKind::Custom,
            asset_id.to_string(),
            AssetClass::Stocks,
            AssetCategory::from_storage(
                crate::context::asset::SYSTEM_CATEGORY_ID.to_string(),
                "generic.uncategorized".to_string(),
            ),
            if asset_id.starts_with("eur-") {
                "EUR"
            } else {
                "USD"
            }
            .to_string(),
            3,
            asset_id.to_string(),
            None,
            false,
            None,
            false,
            false,
        )))
    });
    HoldingTransactionUseCase::new(Arc::new(account), Arc::new(assets))
}

/// A use case holding `held` units bought at 40 before any draft's date.
fn use_case(held: Option<i64>) -> HoldingTransactionUseCase {
    let entries = held
        .filter(|&quantity| quantity > 0)
        .map(|quantity| vec![("2025-01-01", quantity, 40 * M)])
        .unwrap_or_default();
    ledger_use_case(Ok(entries), None)
}

/// A use case whose account holds the asset today and previews a split as `position`
/// (read `reads` times), and whose asset has `price` on 2026-01-01, and a later one
/// on the draft's own date that must not be used.
/// An account the mocked service does not know.
const UNKNOWN_ACCOUNT: &str = "no-such-account";

/// Every account exists for the mocked service, `UNKNOWN_ACCOUNT` apart.
fn expect_known_accounts(account: &mut MockAccountServiceContract) {
    account.expect_get_by_id().returning(|account_id| {
        Ok((account_id != UNKNOWN_ACCOUNT).then(|| {
            let mut account = crate::context::account::Account::new(
                "Account".into(),
                String::new(),
                "EUR".into(),
                false,
            )
            .expect("account");
            account.id = account_id.into();
            account
        }))
    });
}

fn split_use_case(
    position: Result<StockSplitPosition, AccountError>,
    reads: usize,
    price: Option<i64>,
) -> HoldingTransactionUseCase {
    split_use_case_holding(Some(4 * M), position, reads, price)
}

/// As `split_use_case`, with what the account holds of the asset today.
fn split_use_case_holding(
    held_today: Option<i64>,
    position: Result<StockSplitPosition, AccountError>,
    reads: usize,
    price: Option<i64>,
) -> HoldingTransactionUseCase {
    let mut account = MockAccountServiceContract::new();
    expect_known_accounts(&mut account);
    account
        .expect_get_holding_by_account_asset()
        .returning(move |account_id, asset_id| {
            Ok(held_today.map(|quantity| {
                Holding::new(
                    account_id.into(),
                    asset_id.into(),
                    crate::shared::domain::quantity::from_surface(quantity),
                    M,
                    0,
                    None,
                )
                .expect("holding")
            }))
        });
    account
        .expect_preview_split()
        .times(reads)
        .returning(move |_, _, _, _| position.clone());
    let mut asset = MockAssetServiceContract::new();
    asset.expect_get_asset_prices().returning(move |asset_id| {
        let on = |date: &str, price: i64| {
            crate::context::asset::AssetPrice::new(
                asset_id.into(),
                date.into(),
                price,
                crate::context::asset::AssetPriceSource::Manual,
            )
            .expect("price")
        };
        Ok(price
            .map(|price| {
                vec![
                    on("2025-12-01", 7 * M),
                    on("2026-01-01", price),
                    on("2026-01-02", 9 * M),
                ]
            })
            .unwrap_or_default())
    });
    HoldingTransactionUseCase::new(Arc::new(account), Arc::new(asset))
}

fn split_draft(size: SplitSize) -> StockSplitDraft {
    StockSplitDraft {
        account_id: "acc-1".into(),
        asset_id: "asset-1".into(),
        date: "2026-01-02".into(),
        size,
        correcting: None,
    }
}

const HELD: StockSplitPosition = StockSplitPosition {
    old_quantity: 4 * M,
    old_average_price: 30 * M,
    new_quantity: 6 * M,
    new_average_price: 20 * M,
};

// SPL-062 — a ratio becomes the factor recording stores, the position is the core's
// preview, and the latest price is carried across the split — each rounded once.
#[tokio::test]
async fn spl_062_a_split_draft_previews_factor_position_and_price() {
    let ratio = |new, old| SplitSize::Ratio {
        new: Some(new),
        old: Some(old),
    };
    let preview = split_use_case(Ok(HELD), 1, Some(100 * M))
        .validate_stock_split_draft(split_draft(ratio(3, 2)))
        .await
        .expect("valid");
    assert_eq!(preview.factor, 1_500_000);
    assert_eq!(preview.position, Some(HELD));
    // 100 / 1.5 = 66.666666…, rounded at the last micro.
    assert_eq!(preview.price_after_split, Some(66_666_667));

    // 1 for 3 does not divide: the factor rounds at the micro (SPL-061).
    let preview = split_use_case(Ok(HELD), 1, None)
        .validate_stock_split_draft(split_draft(ratio(1, 3)))
        .await
        .expect("valid");
    assert_eq!(preview.factor, 333_333);
    assert_eq!(preview.price_after_split, None);
}

// SPL-062 — the first problem is reported as recording would: a date not entered, a
// ratio not typed yet or not positive, and what the account refuses.
#[tokio::test]
async fn spl_062_a_split_draft_reports_its_first_problem() {
    let code_of = |result: Result<StockSplitPreview, TransactionDraftError>| match result {
        Ok(_) => "ok".to_string(),
        Err(error) => serde_json::to_value(&error).expect("serialize")["code"]
            .as_str()
            .expect("code")
            .to_string(),
    };
    let unread = || split_use_case(Ok(HELD), 0, None);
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
        assert_eq!(
            code_of(unread().validate_stock_split_draft(undated).await),
            "DateMissing"
        );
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
        assert_eq!(
            code_of(unread().validate_stock_split_draft(draft).await),
            "SplitFactorNotPositive"
        );
    }
    let refused = split_use_case(Err(AccountError::SplitCollapsesPosition), 1, None)
        .validate_stock_split_draft(split_draft(SplitSize::Factor { factor: 1 }))
        .await;
    assert_eq!(code_of(refused), "SplitCollapsesPosition");
    // An account that does not exist is said after the ratio (#465), and before its
    // position is asked for: with nothing held, a check of the position first would say
    // the position is closed.
    let mut elsewhere = split_draft(SplitSize::Ratio {
        new: Some(0),
        old: Some(1),
    });
    elsewhere.account_id = UNKNOWN_ACCOUNT.into();
    assert_eq!(
        code_of(unread().validate_stock_split_draft(elsewhere).await),
        "SplitFactorNotPositive"
    );
    let mut elsewhere = split_draft(SplitSize::Factor { factor: 2 * M });
    elsewhere.account_id = UNKNOWN_ACCOUNT.into();
    let nothing_held = split_use_case_holding(None, Ok(HELD), 0, None);
    assert_eq!(
        code_of(nothing_held.validate_stock_split_draft(elsewhere).await),
        "AccountNotFound"
    );
}

// DIV-011, FSD-011, SPL-012, FEE-011, INT-011 — an asset is held when its holding has
// a quantity above zero: a closed position keeps its holding at zero and is not, nor
// is an asset the account never had.
#[tokio::test]
async fn an_asset_is_held_only_above_a_quantity_of_zero() {
    for (holding_quantity, held) in [(Some(1), true), (Some(0), false), (None, false)] {
        let use_case = split_use_case_holding(holding_quantity, Ok(HELD), 0, None);
        assert_eq!(use_case.holds("acc-1", "asset-1").await.ok(), Some(held));
    }
}

// SPL-012 — a position closed today is refused before anything is previewed, and a
// price read that fails leaves the check clean, without a price.
#[tokio::test]
async fn spl_062_a_split_draft_needs_a_position_held_today() {
    for held_today in [None, Some(0)] {
        let refused = split_use_case_holding(held_today, Ok(HELD), 0, None)
            .validate_stock_split_draft(split_draft(SplitSize::Factor { factor: 2 * M }))
            .await;
        assert!(matches!(
            refused,
            Err(TransactionDraftError::Account(AccountError::ClosedPosition))
        ));
    }

    let mut account = MockAccountServiceContract::new();
    expect_known_accounts(&mut account);
    account
        .expect_get_holding_by_account_asset()
        .returning(|account_id, asset_id| {
            Ok(Some(
                Holding::new(
                    account_id.into(),
                    asset_id.into(),
                    crate::shared::domain::quantity::from_surface(4 * M),
                    M,
                    0,
                    None,
                )
                .expect("holding"),
            ))
        });
    account
        .expect_preview_split()
        .returning(|_, _, _, _| Ok(HELD));
    let mut asset = MockAssetServiceContract::new();
    asset
        .expect_get_asset_prices()
        .returning(|_| Err(crate::context::asset::AssetError::DatabaseError));
    let preview = HoldingTransactionUseCase::new(Arc::new(account), Arc::new(asset))
        .validate_stock_split_draft(split_draft(SplitSize::Factor { factor: 2 * M }))
        .await
        .expect("valid");
    assert_eq!(
        (preview.position, preview.price_after_split),
        (Some(HELD), None)
    );
}

// SPL-063 — a split being corrected is checked on its date and factor alone: no
// position is read nor previewed.
#[tokio::test]
async fn spl_062_a_corrected_split_is_checked_without_its_position() {
    let mut draft = split_draft(SplitSize::Factor { factor: 2 * M });
    draft.correcting = Some("tx-1".into());
    let preview = split_use_case(Ok(HELD), 0, Some(100 * M))
        .validate_stock_split_draft(draft.clone())
        .await
        .expect("valid");
    assert_eq!((preview.factor, preview.position), (2 * M, None));
    assert_eq!(preview.price_after_split, Some(50 * M));

    draft.size = SplitSize::Factor { factor: M };
    let refused = split_use_case(Ok(HELD), 0, None)
        .validate_stock_split_draft(draft)
        .await;
    assert!(matches!(
        refused,
        Err(TransactionDraftError::Account(
            AccountError::SplitFactorIsOne
        ))
    ));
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
    let preview = use_case(Some(5 * M))
        .validate_draft(sale)
        .await
        .expect("valid");
    assert_eq!(preview.total_amount, 99 * M);
    assert_eq!(preview.realized_pnl, Some(19 * M));

    // Sold under its cost, the gain is a loss.
    let mut cheap = draft(DraftKind::Sell);
    cheap.entered = EnteredAmount::UnitPrice {
        unit_price: 30 * M,
        exchange_rate: M,
        fees: 0,
    };
    let preview = use_case(Some(5 * M))
        .validate_draft(cheap)
        .await
        .expect("valid");
    assert_eq!(preview.realized_pnl, Some(-20 * M));
}

// SEL-032 — a backdated sale within what was held then that leaves a later sale short
// is refused as recording refuses it; one that leaves the later sale enough passes.
#[tokio::test]
async fn sel_032_a_backdated_draft_sale_leaving_a_later_one_short_is_refused() {
    let held = |later_sale: i64| {
        ledger_use_case(
            Ok(vec![
                ("2025-12-01", 10 * M, 40 * M),
                ("2026-03-01", -later_sale, 60 * M),
            ]),
            Some(1),
        )
    };
    let checked = held(9 * M).validate_draft(draft(DraftKind::Sell)).await;
    assert_eq!(code(checked), "CascadingOversell");
    let checked = held(8 * M).validate_draft(draft(DraftKind::Sell)).await;
    assert_eq!(code(checked), "ok");
}

// TDI-031 / SEL-021 — a new sale is checked against the position of its date: nothing
// held then, less held then than is sold and a position that cannot be read are the
// draft's problem, and no gain is previewed. A purchase and a sale being corrected do
// not read the position.
#[tokio::test]
async fn tdi_031_no_gain_is_previewed_where_none_can_be_computed() {
    // Bought after the sale's date; 1 held then, 4 more after; unreadable.
    for (entries, refusal) in [
        (Ok(vec![("2026-02-01", 5 * M, 40 * M)]), "ClosedPosition"),
        (
            Ok(vec![
                ("2025-12-01", M, 40 * M),
                ("2026-02-01", 4 * M, 40 * M),
            ]),
            "Oversell",
        ),
        (Err(AccountError::DatabaseError), "DatabaseError"),
    ] {
        let checked = ledger_use_case(entries, Some(1))
            .validate_draft(draft(DraftKind::Sell))
            .await;
        assert_eq!(code(checked), refusal);
    }

    let purchase = ledger_use_case(Ok(vec![("2025-12-01", 5 * M, 40 * M)]), Some(0))
        .validate_draft(draft(DraftKind::Purchase))
        .await
        .expect("valid");
    assert_eq!(purchase.realized_pnl, None);

    let mut corrected = draft(DraftKind::Sell);
    corrected.correcting = Some("tx-1".into());
    let preview = ledger_use_case(Ok(vec![("2025-12-01", 5 * M, 40 * M)]), Some(0))
        .validate_draft(corrected)
        .await
        .expect("valid");
    assert_eq!(preview.realized_pnl, None);
}

// TDI-030 — the gain is computed on the position of the sale's date, not today's: a
// back-dated sale is set against the average cost of that day.
#[tokio::test]
async fn tdi_030_a_back_dated_sale_uses_the_position_of_its_date() {
    // Held 3 units at 25 on that day (5 today): 2 sold at 50 → 100 − 50 = 50.
    let preview = ledger_use_case(
        Ok(vec![
            ("2025-12-01", 3 * M, 25 * M),
            ("2026-02-01", 2 * M, 100 * M),
        ]),
        Some(1),
    )
    .validate_draft(draft(DraftKind::Sell))
    .await
    .expect("valid");
    assert_eq!(preview.realized_pnl, Some(50 * M));
}

fn code(result: Result<TransactionPreview, TransactionDraftError>) -> String {
    match result {
        Ok(_) => "ok".into(),
        Err(error) => serde_json::to_value(&error).expect("serialize")["code"]
            .as_str()
            .expect("code")
            .to_string(),
    }
}

// TRX-062 — a complete purchase previews what recording it would store.
#[tokio::test]
async fn trx_062_a_complete_purchase_previews_its_total() {
    let preview = use_case(None)
        .validate_draft(draft(DraftKind::Purchase))
        .await;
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
        code(use_case(None).validate_draft(d.clone()).await),
        "AccountMissing"
    );
    d.account_id = "acc-1".into();
    assert_eq!(
        code(use_case(None).validate_draft(d.clone()).await),
        "AssetMissing"
    );
    d.asset_id = "asset-1".into();
    assert_eq!(code(use_case(None).validate_draft(d).await), "DateMissing");
}

fn opening_balance(total_cost: Option<i64>) -> OpeningBalanceDraft {
    OpeningBalanceDraft {
        account_id: "acc-1".into(),
        asset_id: "asset-1".into(),
        date: "2024-06-01".into(),
        quantity: 1_000_000,
        total_cost,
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
    let uc = use_case(None);
    let check =
        |draft: OpeningBalanceDraft| opening_code(uc.validate_opening_balance_draft(&draft));

    assert_eq!(check(opening_balance(Some(5_000_000))), "ok");
    assert_eq!(check(opening_balance(Some(0))), "zero-cost");
    assert_eq!(check(opening_balance(None)), "TotalCostMissing");
}

// TRX-066 — fields not filled come first, in form order; then the rejections recording
// would make, in its order (CSH-061, TRX-044, TRX-045, TRX-046).
#[tokio::test]
async fn trx_066_an_opening_balance_draft_reports_its_first_problem() {
    let uc = use_case(None);
    let check = |edit: &dyn Fn(&mut OpeningBalanceDraft)| {
        let mut draft = opening_balance(Some(5_000_000));
        edit(&mut draft);
        opening_code(uc.validate_opening_balance_draft(&draft))
    };

    assert_eq!(check(&|d| d.account_id.clear()), "AccountMissing");
    assert_eq!(check(&|d| d.asset_id = " ".into()), "AssetMissing");
    assert_eq!(check(&|d| d.date.clear()), "DateMissing");
    assert_eq!(
        check(&|d| d.asset_id = crate::core::cash::system_cash_asset_id("EUR")),
        "OpeningBalanceOnCashAsset"
    );
    assert_eq!(check(&|d| d.quantity = 0), "QuantityNotPositive");
    assert_eq!(check(&|d| d.total_cost = Some(-1)), "InvalidTotalCost");
    assert_eq!(check(&|d| d.date = "2999-01-01".into()), "DateInFuture");
    assert_eq!(
        check(&|d| {
            d.quantity = 0;
            d.total_cost = Some(-1);
            d.date = "2999-01-01".into();
        }),
        "QuantityNotPositive"
    );
    assert_eq!(
        check(&|d| {
            d.asset_id = crate::core::cash::system_cash_asset_id("EUR");
            d.quantity = 0;
        }),
        "OpeningBalanceOnCashAsset"
    );
    assert_eq!(
        check(&|d| {
            d.total_cost = Some(-1);
            d.date = "2999-01-01".into();
        }),
        "InvalidTotalCost"
    );
}

// DIV-022A (#734) — the draft of a dividend whose asset and account share a currency
// reports a rate other than one as the correction would refuse it, and takes a rate of one.
#[tokio::test]
async fn div_022a_a_dividend_draft_within_one_currency_takes_a_rate_of_one() {
    let dividend = |exchange_rate: i64| {
        let mut d = draft(DraftKind::Dividend);
        d.asset_id = "eur-asset".into();
        d.entered = EnteredAmount::UnitPrice {
            unit_price: M,
            exchange_rate,
            fees: 0,
        };
        d
    };
    let code_of = |result: Result<TransactionPreview, TransactionDraftError>| match result {
        Ok(_) => "ok".to_string(),
        Err(error) => serde_json::to_value(&error).expect("serialize")["code"]
            .as_str()
            .expect("code")
            .to_string(),
    };

    assert_eq!(
        code_of(use_case(None).validate_draft(dividend(1_085_000)).await),
        "DividendRateNotOne"
    );
    assert_eq!(
        code_of(use_case(None).validate_draft(dividend(M)).await),
        "ok"
    );
}

// TRX-062 / DIV-040 — a corrected dividend totals its amount at the exchange rate,
// rounded down, whatever its unit price and fees.
#[tokio::test]
async fn div_040_a_dividend_correction_draft_totals_amount_times_rate() {
    let dividend = |quantity: i64, unit_price: i64, exchange_rate: i64, fees: i64| {
        let mut d = draft(DraftKind::Dividend);
        d.quantity = quantity;
        d.entered = EnteredAmount::UnitPrice {
            unit_price,
            exchange_rate,
            fees,
        };
        d
    };
    let total = |d: TransactionDraft| async move {
        use_case(None)
            .validate_draft(d)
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

// TRX-062 / DIV-040 — a corrected dividend is refused as recording it would be, the
// first problem in recording's order: date, amount, unit price, fees, rate, total.
#[tokio::test]
async fn div_040_a_dividend_correction_draft_reports_what_recording_would() {
    let check = |edit: &dyn Fn(&mut TransactionDraft)| {
        let mut d = draft(DraftKind::Dividend);
        d.quantity = 12_500_000;
        d.entered = EnteredAmount::UnitPrice {
            unit_price: 1_000_000,
            exchange_rate: 1_000_000,
            fees: 0,
        };
        edit(&mut d);
        d
    };
    let entered = |unit_price: i64, exchange_rate: i64, fees: i64| EnteredAmount::UnitPrice {
        unit_price,
        exchange_rate,
        fees,
    };
    for (d, expected) in [
        (check(&|d| d.date = "2999-01-01".into()), "DateInFuture"),
        (check(&|d| d.quantity = 0), "QuantityNotPositive"),
        // TRX-020 — a dividend's amount is money: past that limit, whatever its size.
        (check(&|d| d.quantity = i64::MAX), "AmountOutOfRange"),
        (
            check(&|d| d.entered = entered(-1, 1_000_000, 0)),
            "UnitPriceNegative",
        ),
        (
            check(&|d| d.entered = entered(1_000_000, 1_000_000, -1)),
            "FeesNegative",
        ),
        (
            check(&|d| d.entered = entered(1_000_000, 0, 0)),
            "ExchangeRateNotPositive",
        ),
        // Fees are judged before the rate.
        (
            check(&|d| d.entered = entered(1_000_000, 0, -1)),
            "FeesNegative",
        ),
        // One micro-unit at a rate of one micro-unit rounds down to nothing.
        (
            check(&|d| {
                d.quantity = 1;
                d.entered = entered(1_000_000, 1, 0);
            }),
            "TotalAmountNotPositive",
        ),
    ] {
        assert_eq!(code(use_case(None).validate_draft(d).await), expected);
    }
}

// CSH-062 — a draft on the cash line is refused as recording it would be, a purchase
// and a sale alike.
#[tokio::test]
async fn csh_062_a_draft_on_the_cash_line_is_refused() {
    for kind in [DraftKind::Purchase, DraftKind::Sell] {
        let mut d = draft(kind);
        d.asset_id = crate::core::cash::system_cash_asset_id("EUR");
        assert_eq!(
            code(use_case(Some(1_000_000)).validate_draft(d).await),
            "TradeOnCashAsset"
        );
    }
}

// TRX-062 / SEL-022 — a sale above the quantity held is refused with both figures.
#[tokio::test]
async fn trx_062_a_sale_above_the_holding_is_an_oversell() {
    let result = use_case(Some(M + M / 2))
        .validate_draft(draft(DraftKind::Sell))
        .await;
    match result {
        Err(TransactionDraftError::Account(AccountError::Oversell {
            available,
            requested,
        })) => assert_eq!((available, requested), (150_000_000, 200_000_000)),
        other => panic!("expected an oversell, got {other:?}"),
    }
    assert_eq!(
        code(use_case(None).validate_draft(draft(DraftKind::Sell)).await),
        "ClosedPosition"
    );
    assert_eq!(
        code(
            use_case(Some(2 * M))
                .validate_draft(draft(DraftKind::Sell))
                .await
        ),
        "ok"
    );
}

// TRX-062 / SEL-030 — a corrected sale is not checked for oversell here.
#[tokio::test]
async fn trx_062_a_corrected_sale_skips_the_oversell_check() {
    let mut d = draft(DraftKind::Sell);
    d.correcting = Some("tx-1".into());
    assert_eq!(code(use_case(Some(0)).validate_draft(d).await), "ok");
}

// TRX-062 — a figure the account domain rejects comes back with the recording code.
#[tokio::test]
async fn trx_062_a_rejected_figure_keeps_the_recording_code() {
    let mut d = draft(DraftKind::Purchase);
    d.quantity = 0;
    assert_eq!(
        code(use_case(None).validate_draft(d).await),
        "QuantityNotPositive"
    );
}
