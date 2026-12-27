use super::super::tests::{make_pool, micro, seed_cash_asset_row, seed_cash_for_account, setup};
use crate::context::account::domain::entered;
use crate::context::account::TradeOp;
use crate::context::account::TransferTerms;
use crate::shared::domain::quantity::from_surface;

// DIV-045B (#734, from #852) — a dividend the ledger already holds dated before any
// holding does not refuse a replacement with a transfer: the unheld dividends are read
// before the four are taken out.
#[tokio::test]
async fn div_045b_a_dividend_already_before_any_holding_does_not_refuse_a_replacement() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    seed_cash_asset_row(&pool, "EUR").await;
    let mut ids = Vec::new();
    let mut accounts = Vec::new();
    for name in ["Sending", "Receiving"] {
        let account = svc
            .create(name.into(), String::new(), "EUR".into(), false)
            .await
            .unwrap();
        seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
        accounts.push(account.id);
    }
    let (sending, receiving) = (&accounts[0], &accounts[1]);
    svc.record_deposit(sending, entered("2024-01-01"), micro(1_000), None)
        .await
        .unwrap();
    svc.buy_holding(
        sending,
        TradeOp {
            asset_id: asset_id.clone(),
            date: entered("2024-01-02"),
            quantity: from_surface(micro(4)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .await
    .unwrap();
    ids.push(
        svc.sell_holding(
            sending,
            TradeOp {
                asset_id: asset_id.clone(),
                date: entered("2024-04-01"),
                quantity: from_surface(micro(4)),
                unit_price: micro(150),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap()
        .id,
    );
    ids.push(
        svc.record_withdrawal(sending, entered("2024-04-02"), micro(600), None)
            .await
            .unwrap()
            .id,
    );
    ids.push(
        svc.record_deposit(receiving, entered("2024-02-01"), micro(600), None)
            .await
            .unwrap()
            .id,
    );
    ids.push(
        svc.buy_holding(
            receiving,
            TradeOp {
                asset_id: asset_id.clone(),
                date: entered("2024-02-02"),
                quantity: from_surface(micro(4)),
                unit_price: micro(150),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap()
        .id,
    );
    sqlx::query(
        "INSERT INTO transactions (id, account_id, asset_id, transaction_type, date, quantity,
             unit_price, exchange_rate, fees, total_amount, dividend_amount, note, realized_pnl,
             created_at)
         VALUES ('tx-unheld', ?, ?, 'Dividend', '2024-01-10', 0, 1000000, 1000000, 0,
             4000000, 4000000, NULL, NULL, '2024-01-10T10:00:00Z')",
    )
    .bind(receiving)
    .bind(&asset_id)
    .execute(&pool)
    .await
    .expect("seed a dividend dated before any holding");

    svc.preview_replacement(
        &ids,
        sending,
        receiving,
        asset_id,
        TransferTerms {
            date: entered("2024-04-01"),
            quantity_sent: from_surface(micro(4)),
            quantity_received: from_surface(micro(4)),
            exchange_rate: micro(1),
            note: None,
        },
    )
    .await
    .expect("a dividend already before any holding refuses nothing");
}
