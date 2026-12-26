use super::*;
use crate::context::account::entered;
use std::collections::HashMap;

use crate::context::account::WriteOffReason;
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
        "2000-01-01T00:00:00.000000Z",
    );
    let ids: Vec<Option<&str>> = kept.iter().map(|t| t.transfer_id.as_deref()).collect();
    assert_eq!(ids, [Some("t1"), Some("t1"), Some("t1"), None]);
    let later = "9999-01-01T00:00:00.000000Z";
    assert!(whole_links(vec![side(TransactionType::TransferOut, "t3")], &[], later).is_empty());
    // TRF-041 — the side a deleted account left, recorded before the read, stays.
    let orphan = whole_links(
        vec![side(TransactionType::TransferOut, "t4")],
        &[asset()],
        later,
    );
    assert_eq!(orphan.len(), 1);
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
