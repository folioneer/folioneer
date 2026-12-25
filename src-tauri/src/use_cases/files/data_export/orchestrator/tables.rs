//! The export's tables (EXP-031, EXP-033): each table's rows, in its order.

use std::collections::HashMap;

use super::{
    Snapshot, ACCOUNT_COLUMNS, ASSET_COLUMNS, LOT_COLUMNS, PRICE_COLUMNS, RATE_COLUMNS, RATE_ONE,
    TRANSACTION_COLUMNS, UNKNOWN_MOMENT,
};
use crate::context::account::{
    Account, RemovalLot, ReturnOfCapitalFigures, Transaction, TransactionType,
};
use crate::context::asset::{Asset, AssetPrice};
use crate::context::currency::CurrencyRate;
use crate::core::cash::is_cash_asset;
use crate::shared::domain::iso_date::iso_text;
use crate::use_cases::files::data_export::format::{fills, money, quantity, Cell, Table};

fn text(value: impl Into<String>) -> Cell {
    Cell::Text(Some(value.into()))
}

fn optional_text(value: Option<impl Into<String>>) -> Cell {
    Cell::Text(value.map(Into::into))
}

fn figure(value: Option<String>) -> Cell {
    Cell::Figure(value)
}

/// EXP-031 / EXP-033 — the four tables, each in its order.
pub(super) fn tables(snapshot: &Snapshot) -> Vec<Table> {
    let mut accounts: Vec<&Account> = snapshot.accounts.iter().collect();
    accounts.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    let mut assets: Vec<&Asset> = snapshot.assets.iter().collect();
    assets.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    let ordered = ordered_transactions(snapshot);
    vec![
        Table {
            name: "accounts",
            columns: ACCOUNT_COLUMNS,
            rows: accounts
                .iter()
                .map(|account| account_row(account))
                .collect(),
        },
        Table {
            name: "assets",
            columns: ASSET_COLUMNS,
            rows: assets.iter().map(|asset| asset_row(asset)).collect(),
        },
        Table {
            name: "transactions",
            columns: TRANSACTION_COLUMNS,
            rows: {
                let assets: HashMap<&str, &Asset> = snapshot
                    .assets
                    .iter()
                    .map(|asset| (asset.id.as_str(), asset))
                    .collect();
                ordered
                    .iter()
                    .map(|(account, transaction)| {
                        transaction_row(
                            account,
                            transaction,
                            assets.get(transaction.asset_id.as_str()).copied(),
                            snapshot.paid_back.get(&transaction.id),
                        )
                    })
                    .collect()
            },
        },
        Table {
            name: "prices",
            columns: PRICE_COLUMNS,
            rows: ordered_prices(snapshot)
                .into_iter()
                .map(|(asset, price)| price_row(asset, price))
                .collect(),
        },
        Table {
            name: "lots",
            columns: LOT_COLUMNS,
            rows: {
                // EXP-033 — in the order of their transactions, then oldest lot first.
                let order: HashMap<&str, usize> = ordered
                    .iter()
                    .enumerate()
                    .map(|(index, (_, transaction))| (transaction.id.as_str(), index))
                    .collect();
                let mut lots: Vec<&(String, RemovalLot)> = snapshot.lots.iter().collect();
                lots.sort_by_key(|(_, lot)| {
                    order
                        .get(lot.transaction_id.as_str())
                        .copied()
                        .unwrap_or(usize::MAX)
                });
                lots.into_iter()
                    .map(|(account_id, lot)| lot_row(account_id, lot))
                    .collect()
            },
        },
        Table {
            name: "rates",
            columns: RATE_COLUMNS,
            rows: {
                // EXP-033 — by their two currencies, then date.
                let mut rates: Vec<&CurrencyRate> = snapshot.rates.iter().collect();
                rates.sort_by(|a, b| {
                    (&a.from_currency, &a.to_currency, &a.date).cmp(&(
                        &b.from_currency,
                        &b.to_currency,
                        &b.date,
                    ))
                });
                rates.into_iter().map(rate_row).collect()
            },
        },
    ]
}

/// EXP-026 — one lot a removal took, or a return of capital lowered.
fn lot_row(account_id: &str, lot: &RemovalLot) -> Vec<Cell> {
    vec![
        text(&lot.transaction_id),
        text(account_id),
        text(&lot.asset_id),
        text(iso_text(lot.acquired_on)),
        figure(Some(quantity(&lot.asset_id, lot.quantity))),
        figure(Some(money(lot.cost))),
        Cell::Flag(lot.free),
    ]
}

/// EXP-027 — one recorded exchange rate.
fn rate_row(rate: &CurrencyRate) -> Vec<Cell> {
    vec![
        text(&rate.from_currency),
        text(&rate.to_currency),
        text(&rate.date),
        figure(Some(money(rate.rate))),
        text(rate.source.to_string()),
    ]
}

fn account_row(account: &Account) -> Vec<Cell> {
    vec![
        text(&account.id),
        text(&account.name),
        text(&account.bank_name),
        text(&account.currency),
        optional_text(account.country.as_deref()),
        optional_text(account.wrapper.as_deref()),
        optional_text(account.holder.as_deref()),
        Cell::Flag(account.management_fees_enabled),
        text(account.cost_basis_method.as_str()),
        Cell::Flag(account.archived),
    ]
}

fn asset_row(asset: &Asset) -> Vec<Cell> {
    vec![
        text(&asset.id),
        text(&asset.name),
        text(&asset.reference),
        optional_text(asset.isin.as_deref()),
        text(asset.kind.to_string()),
        text(asset.class.to_string()),
        text(&asset.currency),
        text(&asset.category.name),
        Cell::Number(i64::from(asset.risk_level)),
        optional_text(
            asset
                .exchange
                .as_ref()
                .map(|exchange| exchange.code.as_str()),
        ),
        Cell::Flag(asset.interest_bearing),
        Cell::Flag(asset.price_refresh_blocked),
        Cell::Flag(asset.is_archived),
    ]
}

/// EXP-033 — transactions by account name, account, date, the moment entered (an unknown
/// one first), then identifier: the replay's order (TRX-036).
fn ordered_transactions(snapshot: &Snapshot) -> Vec<(&Account, &Transaction)> {
    let accounts: HashMap<&str, &Account> = snapshot
        .accounts
        .iter()
        .map(|account| (account.id.as_str(), account))
        .collect();
    let mut rows: Vec<(&Account, &Transaction)> = snapshot
        .transactions
        .iter()
        .filter_map(|transaction| {
            accounts
                .get(transaction.account_id.as_str())
                .map(|account| (*account, transaction))
        })
        .collect();
    rows.sort_by(|(a, x), (b, y)| {
        (&a.name, &a.id, &x.date, &x.created_at, &x.id).cmp(&(
            &b.name,
            &b.id,
            &y.date,
            &y.created_at,
            &y.id,
        ))
    });
    rows
}

/// EXP-033 — prices by asset reference, asset, then date.
fn ordered_prices(snapshot: &Snapshot) -> Vec<(&Asset, &AssetPrice)> {
    let assets: HashMap<&str, &Asset> = snapshot
        .assets
        .iter()
        .map(|asset| (asset.id.as_str(), asset))
        .collect();
    let mut rows: Vec<(&Asset, &AssetPrice)> = snapshot
        .prices
        .iter()
        .filter_map(|price| {
            assets
                .get(price.asset_id.as_str())
                .map(|asset| (*asset, price))
        })
        .collect();
    rows.sort_by(|(a, x), (b, y)| {
        (&a.reference, &a.id, &x.date).cmp(&(&b.reference, &b.id, &y.date))
    });
    rows
}

/// EXP-031 — one transaction, each type filling its own figures (`fills`), the others empty.
fn transaction_row(
    account: &Account,
    transaction: &Transaction,
    asset: Option<&Asset>,
    paid_back: Option<&ReturnOfCapitalFigures>,
) -> Vec<Cell> {
    use TransactionType::*;
    let kind = transaction.transaction_type;
    let filled = fills(kind);
    let on_cash = is_cash_asset(&transaction.asset_id);
    let fill = |fills: bool, value: i64| -> Option<String> { fills.then(|| money(value)) };
    let is_transfer = matches!(kind, TransferOut | TransferIn);
    let quantity_text = if kind.holds_its_own_figure() {
        "0".to_string()
    } else {
        quantity(&transaction.asset_id, transaction.quantity)
    };
    let asset_currency = asset.map_or(account.currency.as_str(), |asset| asset.currency.as_str());
    let one_between_two =
        asset_currency != account.currency && transaction.exchange_rate == RATE_ONE;
    // FXR-043 — an opening balance kept at one between two currencies has no rate recorded.
    let has_rate = filled.exchange_rate
        && !(kind == OpeningBalance
            && asset_currency != account.currency
            && transaction.given_rate().is_none());
    let dividend_currency = (kind == Dividend).then(|| {
        if one_between_two {
            account.currency.clone()
        } else {
            asset_currency.to_string()
        }
    });
    let entered_at =
        (transaction.created_at != UNKNOWN_MOMENT).then(|| transaction.created_at.clone());
    vec![
        text(&transaction.id),
        text(&account.id),
        text(&account.name),
        text(&account.currency),
        text(iso_text(transaction.date)),
        text(kind.to_string()),
        Cell::Text((!on_cash).then(|| transaction.asset_id.clone())),
        Cell::Text(asset.map(|asset| asset.name.clone())),
        Cell::Text(asset.map(|asset| asset.reference.clone())),
        Cell::Text(asset.and_then(|asset| asset.isin.clone())),
        figure(Some(quantity_text)),
        figure(fill(filled.unit_price, transaction.unit_price)),
        figure(fill(has_rate, transaction.exchange_rate)),
        figure(fill(filled.fees, transaction.fees)),
        figure(fill(filled.total_amount, transaction.total_amount)),
        figure(
            transaction
                .realized_pnl
                .filter(|_| filled.realized_pnl)
                .map(money),
        ),
        figure(
            transaction
                .split_factor
                .filter(|_| kind == Split)
                .map(money),
        ),
        figure(
            transaction
                .dividend_amount
                .filter(|_| kind == Dividend)
                .map(money),
        ),
        Cell::Text(dividend_currency),
        // ROC-050 — a return of capital's total received, then what the replay computes at
        // its place.
        figure(
            transaction
                .received_amount
                .filter(|_| kind == ReturnOfCapital)
                .map(money),
        ),
        Cell::Text(transaction.received_currency.clone()),
        figure(paid_back.map(|found| found.quantity_held.clone())),
        figure(paid_back.map(|found| money(found.cost_before))),
        figure(paid_back.map(|found| money(found.cost_lowered))),
        Cell::Text(
            transaction
                .write_off_reason
                .map(|reason| reason.to_string()),
        ),
        Cell::Text(
            transaction
                .transfer_id
                .clone()
                .filter(|_| is_transfer || kind == WriteOff),
        ),
        Cell::Text(transaction.share_exchange_id.clone()),
        figure(
            transaction
                .value_received
                .filter(|_| kind == ShareExchangeReceived)
                .map(money),
        ),
        // SHX-053 — a spin-off's percentage, in percent, on its given side.
        figure(
            transaction
                .spin_off_percentage
                .filter(|_| kind == ShareExchangeGiven)
                .map(money),
        ),
        // FRA-051 — the operation group a line was recorded with.
        Cell::Text(transaction.operation_group_id.clone()),
        Cell::Flag(transaction.added_deposit),
        Cell::Text(transaction.note.clone()),
        Cell::Text(entered_at),
    ]
}

fn price_row(asset: &Asset, price: &AssetPrice) -> Vec<Cell> {
    vec![
        text(&asset.id),
        text(&asset.reference),
        text(&price.date),
        figure(Some(money(price.price))),
        text(&asset.currency),
        text(price.source.to_string()),
    ]
}
