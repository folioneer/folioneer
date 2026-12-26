//! Data export orchestrator (EXP): reads the portfolio, builds the six tables and writes
//! them as CSV or JSON in the chosen folder, complete or not at all.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;

/// EXP-031 / EXP-033 — the tables and their rows.
mod tables;
use tables::tables;

use super::error::DataExportError;
use super::format::{account_file_names, csv, format_file, import_mapper_file, json, Cell, Table};
use crate::context::account::{
    Account, AccountService, RemovalLot, ReturnOfCapitalFigures, Transaction, TransactionType,
};
use crate::context::asset::{Asset, AssetPrice, AssetServiceContract};
use crate::context::currency::{CurrencyRate, CurrencyService};
use crate::context::profile::across_profiles;
use crate::core::cash::is_cash_asset;
use crate::core::logger::BACKEND;
use crate::shared::infrastructure::chosen_folder::{write_file, write_folder};

/// EXP-010 — the export's form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ExportFormat {
    /// A folder of CSV files (EXP-011).
    Csv,
    /// One JSON file (EXP-012).
    Json,
}

/// EXP-016 — where the export went and what it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ExportReport {
    /// The folder or the file written.
    pub written_to: String,
    /// How many accounts it holds.
    pub accounts: u32,
    /// How many assets it holds.
    pub assets: u32,
    /// How many transactions it holds.
    pub transactions: u32,
    /// How many prices it holds.
    pub prices: u32,
}

const ACCOUNT_COLUMNS: &[&str] = &[
    "id",
    "name",
    "bank",
    "currency",
    "country",
    "wrapper",
    "holder",
    "management_fees_enabled",
    "cost_basis_method",
    "archived",
];
const ASSET_COLUMNS: &[&str] = &[
    "id",
    "name",
    "reference",
    "isin",
    "kind",
    "class",
    "currency",
    "category",
    "risk_level",
    "exchange",
    "interest_bearing",
    "price_typed_by_hand",
    "archived",
];
const TRANSACTION_COLUMNS: &[&str] = &[
    "id",
    "account_id",
    "account_name",
    "account_currency",
    "date",
    "type",
    "asset_id",
    "asset_name",
    "asset_reference",
    "asset_isin",
    "quantity",
    "unit_price",
    "exchange_rate",
    "fees",
    "total_amount",
    "realized_pnl",
    "split_factor",
    "dividend_amount",
    "dividend_currency",
    "received_amount",
    "received_currency",
    "quantity_held",
    "cost_before",
    "cost_lowered",
    "write_off_reason",
    "transfer_id",
    "share_exchange_id",
    "value_received",
    "spin_off_percentage",
    "operation_group_id",
    "added_deposit",
    "note",
    "entered_at",
];
const PRICE_COLUMNS: &[&str] = &[
    "asset_id",
    "asset_reference",
    "date",
    "price",
    "currency",
    "source",
];

/// EXP-026 — the lots' columns.
const LOT_COLUMNS: &[&str] = &[
    "transaction_id",
    "account_id",
    "asset_id",
    "acquired_on",
    "quantity_taken",
    "cost_taken",
    "free",
];

/// EXP-027 — the exchange rates' columns.
const RATE_COLUMNS: &[&str] = &["from_currency", "to_currency", "date", "rate", "source"];

/// The moment a transaction entered before that moment was kept holds (TRX-036).
const UNKNOWN_MOMENT: &str = "1970-01-01T00:00:00Z";
/// A rate of one, in micro-units: between two currencies, a dividend entered in the account's
/// currency (DIV-029, DIV-043).
const RATE_ONE: i64 = 1_000_000;

/// What was read, the links between its parts already held (EXP-022).
struct Snapshot {
    accounts: Vec<Account>,
    assets: Vec<Asset>,
    transactions: Vec<Transaction>,
    prices: Vec<AssetPrice>,
    /// EXP-027 — every recorded exchange rate.
    rates: Vec<CurrencyRate>,
    /// EXP-026 — the lots each removal took, with its account's identifier.
    lots: Vec<(String, RemovalLot)>,
    /// ROC-050 — what the replay computes at each return of capital's place, by transaction.
    paid_back: HashMap<String, ReturnOfCapitalFigures>,
}

/// EXP — reads every account, asset, transaction, price and currency rate, and writes them.
pub struct DataExportUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
}

impl DataExportUseCase {
    /// The use case over the account, asset and currency services.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
        }
    }

    /// EXP-010 to EXP-016 — writes the export into `folder` and says where and how much.
    pub async fn export(
        &self,
        format: ExportFormat,
        folder: &Path,
    ) -> Result<ExportReport, DataExportError> {
        if !tokio::fs::metadata(folder)
            .await
            .is_ok_and(|metadata| metadata.is_dir())
        {
            return Err(DataExportError::FolderUnavailable);
        }
        let snapshot = across_profiles(self.read()).await?;
        let today = chrono::Local::now()
            .date_naive()
            .format("%Y-%m-%d")
            .to_string();
        let exported_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let tables = tables(&snapshot);
        let stem = format!("folioneer-export-{today}");
        let written_to = match format {
            ExportFormat::Csv => {
                let files = csv_files(&tables, &snapshot, &exported_at, &today)?;
                write_folder(folder, &stem, files).await
            }
            ExportFormat::Json => {
                write_file(
                    folder,
                    &stem,
                    "json",
                    json(&tables, &exported_at).as_bytes(),
                )
                .await
            }
        }
        .map_err(write_failed)?;
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Ok(ExportReport {
            written_to: written_to.to_string_lossy().into_owned(),
            accounts: count(snapshot.accounts.len()),
            assets: count(snapshot.assets.len()),
            transactions: count(snapshot.transactions.len()),
            prices: count(snapshot.prices.len()),
        })
    }

    /// EXP-020 / EXP-022 — the accounts and their transactions, then the assets and their
    /// prices; a transaction whose asset was not read, and a transfer recorded or removed
    /// while the export reads with a side missing, is left out, so every link the export
    /// holds is whole. The reads are not one database transaction: the links hold through
    /// these filters.
    async fn read(&self) -> Result<Snapshot, DataExportError> {
        let started = chrono::Utc::now()
            .format("%Y-%m-%dT%H:%M:%S%.6fZ")
            .to_string();
        let database = |e: &dyn std::fmt::Debug, what: &str| {
            tracing::error!(target: BACKEND, err = ?e, what, "data export: read failed");
            DataExportError::DatabaseError
        };
        let accounts = self
            .account_service
            .get_all()
            .await
            .map_err(|e| database(&e, "accounts"))?;
        let mut transactions = Vec::new();
        let mut lots = Vec::new();
        let mut paid_back = HashMap::new();
        for account in &accounts {
            let own = self
                .account_service
                .get_all_transactions_for_account(&account.id)
                .await
                .map_err(|e| database(&e, "transactions"))?;
            // EXP-026 — the lots each removal took, replayed over the account's whole history.
            lots.extend(
                Account::removal_lots_in(&own, account.cost_basis_method)
                    .into_iter()
                    .map(|lot| (account.id.clone(), lot)),
            );
            paid_back.extend(Account::return_of_capital_figures_in(
                &own,
                account.cost_basis_method,
            ));
            transactions.extend(own);
        }
        let assets = self
            .asset_service
            .get_non_cash_assets()
            .await
            .map_err(|e| database(&e, "assets"))?;
        let mut prices = Vec::new();
        for asset in &assets {
            prices.extend(
                self.asset_service
                    .get_asset_prices(&asset.id)
                    .await
                    .map_err(|e| database(&e, "prices"))?,
            );
        }
        let mut rates = Vec::new();
        let pairs = self
            .currency_service
            .list_currency_pairs()
            .await
            .map_err(|e| database(&e, "currency pairs"))?;
        for pair in pairs {
            rates.extend(
                self.currency_service
                    .list_currency_rates(pair.from_currency, pair.to_currency)
                    .await
                    .map_err(|e| database(&e, "rates"))?,
            );
        }
        let left_alone = self.left_alone(&transactions, &started).await?;
        let transactions = whole_links(transactions, &assets, &left_alone);
        // EXP-022 — only the lots of a removal the export holds.
        let kept: HashSet<&str> = transactions.iter().map(|t| t.id.as_str()).collect();
        let lots: Vec<(String, RemovalLot)> = lots
            .into_iter()
            .filter(|(_, lot)| kept.contains(lot.transaction_id.as_str()))
            .collect();
        Ok(Snapshot {
            accounts,
            assets,
            transactions,
            prices,
            rates,
            lots,
            paid_back,
        })
    }

    /// TRF-041 — among the transfers read by one side, those a deleted account left so: that
    /// side was recorded before the export began reading (`started`), and its account, read once
    /// more after every other, still holds it. A transfer recorded since fails the first, one
    /// removed since the second.
    async fn left_alone(
        &self,
        transactions: &[Transaction],
        started: &str,
    ) -> Result<HashSet<String>, DataExportError> {
        let one_sided = one_sided(transactions);
        let accounts: HashSet<&str> = transactions
            .iter()
            .filter(|t| {
                t.transfer_id
                    .as_ref()
                    .is_some_and(|id| one_sided.contains(id))
            })
            .map(|t| t.account_id.as_str())
            .collect();
        let mut left_alone = HashSet::new();
        for account_id in accounts {
            let held = self
                .account_service
                .get_all_transactions_for_account(account_id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, err = ?e, "data export: an account could not be read again");
                    DataExportError::DatabaseError
                })?;
            left_alone.extend(
                held.into_iter()
                    .filter(|transaction| transaction.created_at.as_str() < started)
                    .filter_map(|transaction| transaction.transfer_id)
                    .filter(|transfer_id| one_sided.contains(transfer_id)),
            );
        }
        Ok(left_alone)
    }
}

/// The transfers `transactions` hold by one side only.
fn one_sided(transactions: &[Transaction]) -> HashSet<String> {
    let of = |side: TransactionType| -> HashSet<&String> {
        transactions
            .iter()
            .filter(|transaction| transaction.transaction_type == side)
            .filter_map(|transaction| transaction.transfer_id.as_ref())
            .collect()
    };
    of(TransactionType::TransferOut)
        .symmetric_difference(&of(TransactionType::TransferIn))
        .map(|transfer_id| (*transfer_id).clone())
        .collect()
}

/// EXP-022 — the transactions whose links are whole: on the cash or on an asset read, and a
/// transfer with both its sides — its fee in kind with them — or with the one side its deleted
/// account left (`left_alone`, TRF-041); any other side alone is a transfer recorded or removed
/// between two reads, and is left out. A share exchange's parts need no filter: they live in one
/// account, written together and read together by that account's one read (SHX-029).
fn whole_links(
    transactions: Vec<Transaction>,
    assets: &[Asset],
    left_alone: &HashSet<String>,
) -> Vec<Transaction> {
    let asset_ids: HashSet<&str> = assets.iter().map(|asset| asset.id.as_str()).collect();
    let one_sided = one_sided(&transactions);
    let is_whole =
        |transfer_id: &String| !one_sided.contains(transfer_id) || left_alone.contains(transfer_id);
    transactions
        .into_iter()
        .filter(|transaction| {
            is_cash_asset(&transaction.asset_id)
                || asset_ids.contains(transaction.asset_id.as_str())
        })
        .filter(|transaction| transaction.transfer_id.as_ref().is_none_or(is_whole))
        .collect()
}

/// EXP-011 — the files of the CSV folder, by name.
fn csv_files(
    tables: &[Table],
    snapshot: &Snapshot,
    exported_at: &str,
    today: &str,
) -> Result<Vec<(String, Vec<u8>)>, DataExportError> {
    let mut files: Vec<(String, Vec<u8>)> = tables
        .iter()
        .map(|table| (format!("{}.csv", table.name), csv(table).into_bytes()))
        .collect();
    files.push(("format.json".into(), format_file(exported_at).into_bytes()));
    let names = account_file_names(
        &snapshot
            .accounts
            .iter()
            .map(|account| (account.id.clone(), account.name.clone()))
            .collect::<Vec<_>>(),
    );
    if let Some(transactions) = tables.iter().find(|table| table.name == "transactions") {
        for account in &snapshot.accounts {
            let rows: Vec<Vec<Cell>> = transactions
                .rows
                .iter()
                .filter(|row| matches!(row.get(1), Some(Cell::Text(Some(id))) if *id == account.id))
                .cloned()
                .collect();
            if rows.is_empty() {
                continue;
            }
            let Some(name) = names.get(&account.id) else {
                continue;
            };
            let table = Table {
                name: "transactions",
                columns: TRANSACTION_COLUMNS,
                rows,
            };
            files.push((name.clone(), csv(&table).into_bytes()));
        }
    }
    let mapper = import_mapper_file(today).map_err(|e| {
        tracing::error!(target: BACKEND, err = ?e, "data export: mapper not written");
        DataExportError::WriteFailed
    })?;
    files.push(("import-mapper.json".into(), mapper));
    Ok(files)
}

fn write_failed(e: std::io::Error) -> DataExportError {
    tracing::error!(target: BACKEND, err = ?e, "data export: write failed");
    DataExportError::WriteFailed
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
