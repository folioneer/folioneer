use super::*;
use crate::context::account::entered;
use std::collections::HashMap;

use crate::context::account::{
    MockAccountRepository, MockHoldingRepository, MockTransactionRepository, WriteOffReason,
};
use crate::context::asset::{
    AssetService, MockAssetCategoryRepository, MockAssetPriceRepository, MockAssetRepository,
};
use crate::context::currency::{MockCurrencyPairRepository, MockCurrencyRateRepository};
use crate::shared::domain::quantity::from_surface;

fn side(kind: TransactionType, transfer_id: &str) -> Transaction {
    Transaction::new_transfer_side(
        "acc".into(),
        "asset".into(),
        kind,
        entered("2024-01-01"),
        from_surface(1_000_000),
        1_000_000,
        1_000_000,
        None,
        transfer_id.into(),
    )
    .expect("side")
}

fn asset() -> Asset {
    Asset::restore(
        "asset".into(),
        crate::context::asset::AssetKind::Listed,
        "Acme".into(),
        crate::context::asset::AssetClass::Stocks,
        crate::context::asset::AssetCategory::default(),
        "EUR".into(),
        3,
        "ACM".into(),
        None,
        false,
        None,
        false,
        false,
    )
}

// EXP-022 — a transfer is kept with both sides and its fee in kind; one being written,
// a side missing, is left out; a transaction on an asset not read is left out; the cash
// is always kept.
#[test]
fn a_transfer_and_its_fee_are_whole_or_absent() {
    let mut fee = Transaction::write_off(
        "acc".into(),
        "asset".into(),
        entered("2024-01-01"),
        from_surface(1_000_000),
        WriteOffReason::NetworkFee,
        None,
    )
    .expect("write-off")
    .with_transfer_id(Some("t1".into()));
    fee.total_amount = 0;
    let kept = whole_links(
        vec![
            side(TransactionType::TransferOut, "t1"),
            side(TransactionType::TransferIn, "t1"),
            fee,
            side(TransactionType::TransferOut, "t2"),
            Transaction::new_deposit(
                "acc".into(),
                "system-cash-eur".into(),
                entered("2024-01-01"),
                1_000_000,
                None,
            )
            .expect("deposit"),
        ],
        &[asset()],
        &HashSet::new(),
    );
    let ids: Vec<Option<&str>> = kept.iter().map(|t| t.transfer_id.as_deref()).collect();
    assert_eq!(ids, [Some("t1"), Some("t1"), Some("t1"), None]);
    // TRF-041 — the side a deleted account left stays.
    let orphan = whole_links(
        vec![side(TransactionType::TransferOut, "t4")],
        &[asset()],
        &HashSet::from(["t4".to_string()]),
    );
    assert_eq!(orphan.len(), 1);
}

/// What the export reads of two accounts whose first reads give the sides of `read`, and any
/// later one those of `stored`.
async fn exported(read: [Vec<Transaction>; 2], stored: Vec<Transaction>) -> Vec<Transaction> {
    let account =
        |id: &str| Account::restore(id.into(), id.into(), String::new(), "EUR".into(), false);
    let mut accounts = MockAccountRepository::new();
    accounts
        .expect_get_all()
        .returning(move || Ok(vec![account("from"), account("to")]));
    accounts
        .expect_get_by_id()
        .returning(move |id| Ok(Some(account(id))));
    let mut transactions = MockTransactionRepository::new();
    for (id, first) in ["from", "to"].into_iter().zip(read) {
        transactions
            .expect_get_all_for_account()
            .withf(move |asked| asked == id)
            .times(1)
            .return_once(move |_| Ok(first));
    }
    transactions
        .expect_get_all_for_account()
        .returning(move |id| {
            let own = stored.iter().filter(|t| t.account_id == id);
            Ok(own.cloned().collect())
        });
    let mut assets = MockAssetRepository::new();
    assets
        .expect_get_all_including_archived()
        .returning(|| Ok(vec![asset()]));
    assets.expect_get_by_id().returning(|_| Ok(Some(asset())));
    let mut prices = MockAssetPriceRepository::new();
    prices
        .expect_get_all_for_asset()
        .returning(|_| Ok(Vec::new()));
    let mut pairs = MockCurrencyPairRepository::new();
    pairs
        .expect_list_pairs_with_latest_rate()
        .returning(|| Ok(Vec::new()));
    let export = DataExportUseCase::new(
        Arc::new(AccountService::new(
            Box::new(accounts),
            Box::new(MockHoldingRepository::new()),
            Box::new(transactions),
        )),
        Arc::new(AssetService::new(
            Box::new(assets),
            Box::new(MockAssetCategoryRepository::new()),
            Box::new(prices),
        )),
        Arc::new(CurrencyService::new(
            Box::new(pairs),
            Box::new(MockCurrencyRateRepository::new()),
        )),
    );
    let read = across_profiles(export.read()).await.expect("read");
    read.transactions
}

// EXP-022 (#1115) — a transfer removed between the reads of its two accounts is not exported by
// its first side, whenever it was recorded; the side a deleted account left is (TRF-041), and a
// transfer recorded between them is not either.
#[tokio::test]
async fn exp_022_a_transfer_that_changes_between_two_reads_is_whole_or_absent() {
    let mut out = side(TransactionType::TransferOut, "t1");
    out.account_id = "from".into();
    let mut into = side(TransactionType::TransferIn, "t1");
    into.account_id = "to".into();

    let removed = exported([vec![out.clone()], vec![]], vec![]).await;
    assert!(removed.is_empty(), "{removed:?}");

    let left_alone = exported([vec![out.clone()], vec![]], vec![out.clone()]).await;
    assert_eq!(left_alone.len(), 1);

    out.created_at = "9999-01-01T00:00:00.000000Z".into();
    into.created_at = out.created_at.clone();
    let recorded = exported([vec![], vec![into.clone()]], vec![out, into]).await;
    assert!(recorded.is_empty(), "{recorded:?}");
}

// EXP-023 / EXP-033 — a transaction entered before its moment was kept sorts first on its
// day, as the replay does, and its moment is written empty.
#[test]
fn an_unknown_moment_sorts_first_and_is_written_empty() {
    let mut account =
        Account::new("Main".into(), String::new(), "EUR".into(), false).expect("account");
    account.id = "acc".into();
    let deposit = |amount: i64| {
        Transaction::new_deposit(
            "acc".into(),
            "system-cash-eur".into(),
            entered("2024-01-01"),
            amount,
            None,
        )
        .expect("deposit")
    };
    let recent = deposit(2_000_000);
    let mut older = deposit(1_000_000);
    older.created_at = UNKNOWN_MOMENT.into();
    let snapshot = Snapshot {
        accounts: vec![account],
        assets: Vec::new(),
        transactions: vec![recent, older],
        prices: Vec::new(),
        rates: Vec::new(),
        lots: Vec::new(),
        paid_back: HashMap::new(),
    };
    let table = &tables(&snapshot)[2];
    let total = |row: &Vec<Cell>| row[14].clone();
    assert_eq!(total(&table.rows[0]), Cell::Figure(Some("1".into())));
    let entered_at = table
        .columns
        .iter()
        .position(|column| *column == "entered_at")
        .expect("an entered_at column");
    assert_eq!(table.rows[0][entered_at], Cell::Text(None));
    assert_eq!(total(&table.rows[1]), Cell::Figure(Some("2".into())));
}
