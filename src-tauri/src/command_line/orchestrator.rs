//! Running a command (CLI-011, CLI-012): the account and asset found by what the user
//! typed, then recorded through the same use case the window calls.

use jiff::civil::Date;
use std::sync::Arc;

use serde::Serialize;

use crate::context::account::{AccountService, Transaction, TransactionType};
use crate::context::asset::AssetPrice;
use crate::context::asset::{
    Asset, AssetClass, AssetError, AssetKind, AssetServiceContract, NamedAsset,
};
use crate::core::BACKEND;

use crate::use_cases::market_data::named_price::{NamedPriceError, NamedPriceUseCase, PriceAt};
use crate::use_cases::shared::by_name::{ByName, PortfolioNames};
use crate::use_cases::transaction::cash::{record_cash, Cash, CashAmount, CashUseCase};
use crate::use_cases::transaction::income::{record_named_dividend, DividendAmount, IncomeUseCase};
use crate::use_cases::transaction::shared::{
    code_of, refusal_from_asset, refusal_from_lookup, Recorded, Refusal,
};
use crate::use_cases::transaction::trade::{record_named_trade, TradeAsked, TradeUseCase};

use super::args::Listed;

/// What a command did.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// It recorded this transaction, in this account and currency, on this asset — none
    /// for cash; an opening balance of zero cost is said so (TRX-065).
    Recorded {
        transaction: Box<Transaction>,
        account_name: String,
        currency: String,
        asset_reference: Option<String>,
        zero_cost: bool,
    },
    /// It added this asset; another asset has the same reference when `reference_shared`
    /// (CLI-026).
    AssetAdded {
        asset: AssetRow,
        reference_shared: bool,
    },
    /// It recorded this price of this asset, in this currency (CLI-029).
    PriceRecorded {
        price: AssetPrice,
        asset_reference: String,
        currency: String,
    },
    /// It listed these accounts or assets, sorted by name.
    Listed(Listing),
    /// It recorded nothing.
    Refused(Refusal),
}

/// What a list command found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listing {
    /// CLI-018 — the accounts.
    Accounts(Vec<AccountRow>),
    /// CLI-019 — the assets a command can name.
    Assets(Vec<AssetRow>),
}

/// An account as `--account` names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountRow {
    /// The account's name.
    pub name: String,
    /// The account's currency.
    pub currency: String,
}

/// An asset as `--asset` names it, with what the text output leaves out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssetRow {
    /// The asset's name.
    pub name: String,
    /// The asset's reference.
    pub reference: String,
    /// The asset's kind.
    pub kind: AssetKind,
    /// The asset's class.
    pub class: AssetClass,
    /// The asset's currency.
    pub currency: String,
    /// The asset's ISIN, when it has one.
    pub isin: Option<String>,
    /// The code of the asset's exchange, when it has one: what follows `@` in `--asset`.
    pub exchange: Option<String>,
    /// Whether the asset is archived.
    pub archived: bool,
}

/// CLI-011/012 — asks each use case for what a command names, then records through it: a
/// transaction through the same use case the window calls. An interface adapter, like the Tauri commands.
pub struct CommandRunner {
    /// CLI-029 — a price by its asset's name.
    prices: NamedPriceUseCase,
    by_name: ByName,
    /// CLI-012 — the opening balance, the purchase and the sale.
    trade: TradeUseCase,
    /// CLI-027 — the deposit and the withdrawal.
    cash: CashUseCase,
    /// `command-line.md § holding dividend` — the dividend.
    income: IncomeUseCase,
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl CommandRunner {
    /// Wires the runner over the account and asset services.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            prices: NamedPriceUseCase::new(Arc::clone(&asset_service)),
            by_name: ByName::new(Arc::new(PortfolioNames {
                accounts: Arc::clone(&account_service),
                assets: Arc::clone(&asset_service),
            })),
            trade: TradeUseCase::new(Arc::clone(&account_service), Arc::clone(&asset_service)),
            cash: CashUseCase::new(Arc::clone(&account_service), Arc::clone(&asset_service)),
            income: IncomeUseCase::new(Arc::clone(&account_service), Arc::clone(&asset_service)),
            account_service,
            asset_service,
        }
    }

    /// CLI-026 — adds an asset through the core, which decides what the command left out.
    pub async fn add_asset(&self, named: NamedAsset) -> Outcome {
        match self.asset_service.add_named_asset(named).await {
            Ok(added) => Outcome::AssetAdded {
                asset: row_of(added.asset),
                reference_shared: added.reference_shared,
            },
            Err(AssetError::CategoryNameNotFound { name }) => Outcome::Refused(Refusal {
                code: "CategoryNotFound".to_string(),
                message: format!("no category named \"{}\"", name.escape_debug()),
            }),
            Err(error) => {
                let code = code_of(&error);
                Outcome::Refused(Refusal {
                    message: format!("refused by the rules ({code})"),
                    code,
                })
            }
        }
    }

    /// CLI-018 / CLI-019 — what a list command asks for, in the core's order.
    pub async fn list(&self, listed: Listed) -> Outcome {
        match listed {
            Listed::Accounts => match self.account_service.get_all_by_name().await {
                Ok(accounts) => Outcome::Listed(Listing::Accounts(
                    accounts
                        .into_iter()
                        .map(|account| AccountRow {
                            name: account.name,
                            currency: account.currency,
                        })
                        .collect(),
                )),
                Err(error) => {
                    tracing::error!(target: BACKEND, err = ?error, "command line: account list failed");
                    Outcome::Refused(unreadable())
                }
            },
            Listed::Assets { archived } => {
                match self
                    .asset_service
                    .get_non_cash_assets_by_name(archived)
                    .await
                {
                    Ok(assets) => {
                        Outcome::Listed(Listing::Assets(assets.into_iter().map(row_of).collect()))
                    }
                    Err(error) => {
                        tracing::error!(target: BACKEND, err = ?error, "command line: asset list failed");
                        Outcome::Refused(unreadable())
                    }
                }
            }
        }
    }

    /// CLI-029 — records a price of the asset named, as the owner's own.
    pub async fn record_price(&self, price: PriceAt, today: Date) -> Outcome {
        match self.prices.record_price_named(price, today).await {
            Ok(recorded) => Outcome::PriceRecorded {
                price: recorded.price,
                asset_reference: recorded.asset_reference,
                currency: recorded.currency,
            },
            Err(NamedPriceError::Name(error)) => Outcome::Refused(refusal_from_lookup(&error)),
            Err(NamedPriceError::Asset(error)) => Outcome::Refused(refusal_from_asset(&error)),
        }
    }

    /// CLI-012 — records an opening balance, a purchase or a sale; `today` is the date used when
    /// the command gives none.
    pub async fn run(&self, asked: TradeAsked, today: Date) -> Outcome {
        recorded(record_named_trade(&self.by_name, &self.trade, asked, today).await)
    }

    /// CLI-027 — moves cash into or out of the account named; `today` as `run` takes it.
    pub async fn run_cash(&self, cash: CashAmount, way: Cash, today: Date) -> Outcome {
        let outcome = record_cash(&self.by_name, &self.cash, cash, way, today).await;
        recorded(outcome.map_err(Refusal::from))
    }

    /// `command-line.md § holding dividend` — records a dividend; `today` as `run` takes it.
    pub async fn run_dividend(&self, dividend: DividendAmount, today: Date) -> Outcome {
        recorded(record_named_dividend(&self.by_name, &self.income, dividend, today).await)
    }
}

/// What the command line tells of a recording.
fn recorded(outcome: Result<Recorded, Refusal>) -> Outcome {
    match outcome {
        Ok(recorded) => Outcome::Recorded {
            transaction: recorded.transaction,
            account_name: recorded.account_name,
            currency: recorded.currency,
            asset_reference: recorded.asset_reference,
            zero_cost: recorded.zero_cost,
        },
        Err(refusal) => Outcome::Refused(refusal),
    }
}

/// An asset as a list or an addition reports it.
fn row_of(asset: Asset) -> AssetRow {
    AssetRow {
        name: asset.name,
        reference: asset.reference,
        kind: asset.kind,
        class: asset.class,
        currency: asset.currency,
        isin: asset.isin,
        exchange: asset.exchange.map(|exchange| exchange.code),
        archived: asset.is_archived,
    }
}

/// The portfolio could not be read.
fn unreadable() -> Refusal {
    Refusal {
        code: "DatabaseError".to_string(),
        message: "the portfolio could not be read".to_string(),
    }
}

/// Which way a recorded transaction reads in a sentence.
pub fn verb(transaction_type: TransactionType) -> &'static str {
    match transaction_type {
        TransactionType::OpeningBalance => "opened",
        TransactionType::Purchase => "bought",
        TransactionType::Sell => "sold",
        _ => "recorded",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CLI-020 — a recorded transaction reads with the verb of its type.
    #[test]
    fn cli_020_each_type_reads_with_its_verb() {
        assert_eq!(verb(TransactionType::OpeningBalance), "opened");
        assert_eq!(verb(TransactionType::Purchase), "bought");
        assert_eq!(verb(TransactionType::Sell), "sold");
        assert_eq!(verb(TransactionType::Dividend), "recorded");
    }
}
