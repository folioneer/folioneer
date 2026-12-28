//! What an agent asks of a transaction the owner typed, and what the owner's answer does
//! (AGT-080, AGT-087): its removal through the deletion of the window, its change through
//! the correction of the window, each refused when the transaction no longer stands as the
//! owner was shown it.

use jiff::civil::Date;

use super::change::{change_fields, Change, ChangeAsked, CorrectionFields};
use super::orchestrator::{CorrectionUseCase, TRANSACTION_ID_LENGTH};
use crate::context::account::{AccountError, Transaction, TransactionType};
use crate::context::asset::{Asset, AssetClass};
use crate::core::BACKEND;
use crate::use_cases::transaction::shared::{refusal_from_account, Refusal};

/// What the owner was shown of a transaction before answering its removal or change (AGT-081,
/// AGT-088).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsShown {
    /// Its date.
    pub date: Date,
    /// What kind of transaction.
    pub kind: TransactionType,
    /// Its quantity, as decimal text (TRX-024A).
    pub quantity: String,
    /// The currency a dividend's or a return of capital's quantity is in (AGT-081).
    pub payment_currency: Option<String>,
    /// Its amount in the account's currency, in micro-units.
    pub amount: i64,
    /// Its unit price, in micro-units.
    pub unit_price: i64,
    /// Its fees, in micro-units.
    pub fees: i64,
    /// Its exchange rate, in micro-units.
    pub exchange_rate: i64,
    /// Its note.
    pub note: Option<String>,
}

impl AsShown {
    /// Whether `transaction` still stands as the owner was shown it: the same date, type,
    /// quantity and its currency, and total (AGT-081, AGT-088).
    fn stands(&self, transaction: &Transaction) -> bool {
        (
            &transaction.date,
            transaction.transaction_type,
            &transaction.shown_quantity(),
            transaction.payment_currency(),
            transaction.total_amount,
        ) == (
            &self.date,
            self.kind,
            &self.quantity,
            self.payment_currency.as_deref(),
            self.amount,
        )
    }

    /// Whether `transaction` still stands in full as the owner was shown it before a change:
    /// what a removal checks, and its unit price, fees, rate and note, which a yes would
    /// otherwise overwrite (AGT-088).
    fn stands_in_full(&self, transaction: &Transaction) -> bool {
        self.stands(transaction)
            && (
                transaction.unit_price,
                transaction.fees,
                transaction.exchange_rate,
                &transaction.note,
            ) == (self.unit_price, self.fees, self.exchange_rate, &self.note)
    }
}

/// Refuses a part of a transfer (TRF-031, TRF-040) or of a share exchange (SHX-031, SHX-040)
/// the owner typed: it goes with its whole operation, which no tool asks about.
fn ensure_part_of_nothing(transaction: &Transaction) -> Result<(), Refusal> {
    let (error, operation) = if transaction.is_transfer_part() {
        (AccountError::PartOfTransfer, "transfer")
    } else if transaction.is_share_exchange_part() {
        (AccountError::PartOfShareExchange, "share exchange")
    } else {
        return Ok(());
    };
    Err(Refusal {
        message: format!(
            "this is part of a {operation} the owner typed: only the owner corrects or removes it, in Folioneer's window"
        ),
        ..refusal_from_account(&error)
    })
}

/// The refusal of an answer to a transaction that changed since the owner was shown it.
fn transaction_changed() -> Refusal {
    Refusal {
        code: "TransactionChanged".to_string(),
        message: "the transaction changed since the owner was shown it: ask again".to_string(),
    }
}

/// A transaction the owner typed, with what names it for a person (AGT-081).
#[derive(Debug, Clone)]
pub struct TypedTransaction {
    /// The transaction as stored.
    pub transaction: Transaction,
    /// The name of its account.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
    /// Its asset; `None` for a transaction on the account's cash.
    pub asset: Option<Asset>,
}

/// AGT-087 — whether a change leaves `becomes` as `stored` is: nothing it can move moves.
fn unchanged(becomes: &Transaction, stored: &Transaction) -> bool {
    let figures = |t: &Transaction| (t.total_amount, t.unit_price, t.fees, t.exchange_rate);
    becomes.date == stored.date
        && becomes.shown_quantity() == stored.shown_quantity()
        && becomes.payment_currency() == stored.payment_currency()
        && figures(becomes) == figures(stored)
        && becomes.note == stored.note
}

impl CorrectionUseCase {
    /// AGT-080 — the transaction `transaction_id` when the owner typed it, with the names it
    /// is shown by: refused when no transaction has that id, or when an agent recorded it.
    pub async fn typed_by_owner(&self, transaction_id: &str) -> Result<TypedTransaction, Refusal> {
        let not_found = || Refusal {
            code: "TransactionNotFound".to_string(),
            message: "no transaction has this id: list_transactions gives each one's".to_string(),
        };
        // An id is a uuid: anything longer is no transaction, and is not looked up.
        if transaction_id.len() > TRANSACTION_ID_LENGTH {
            return Err(not_found());
        }
        let transaction = self
            .account_service
            .get_transaction_by_id(transaction_id)
            .await
            .map_err(|error| refusal_from_account(&error))?
            .ok_or_else(not_found)?;
        let mark = self
            .account_service
            .agent_recording_of(transaction_id)
            .await
            .map_err(|error| refusal_from_account(&error))?;
        if mark.is_some() {
            return Err(Refusal {
                code: "NotTypedByOwner".to_string(),
                message: "an agent recorded this transaction: change it with cancel_recording or correct_recording, without asking".to_string(),
            });
        }
        let account = self
            .account_service
            .get_by_id(&transaction.account_id)
            .await
            .map_err(|error| refusal_from_account(&error))?
            .ok_or_else(not_found)?;
        let asset = self
            .asset_service
            .get_asset_by_id(&transaction.asset_id)
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "typed_by_owner: the asset could not be read");
                refusal_from_account(&AccountError::DatabaseError)
            })?
            .filter(|asset| asset.class != AssetClass::Cash);
        Ok(TypedTransaction {
            transaction,
            account_name: account.name,
            currency: account.currency,
            asset,
        })
    }

    /// AGT-080 — the transaction the owner typed that an agent may ask to remove: refused as
    /// `typed_by_owner` refuses, as the deletion refuses one of an archived account (ACC-061),
    /// and with `PartOfTransfer` for a part of a transfer, whose deletion would remove the
    /// whole transfer, more than the owner is shown (TRF-040), or `PartOfShareExchange` for a
    /// part of a share exchange (SHX-040); then with each refusal the deletion gives, checked
    /// on the account as it stands, nothing written.
    pub async fn removable_by_owner(
        &self,
        transaction_id: &str,
    ) -> Result<TypedTransaction, Refusal> {
        let typed = self.typed_alone(transaction_id).await?;
        self.account_service
            .check_cancellation(&typed.transaction.account_id, transaction_id)
            .await
            .map_err(|error| refusal_from_account(&error))?;
        Ok(typed)
    }

    /// The transaction the owner typed, in an account not archived, and a part of nothing.
    async fn typed_alone(&self, transaction_id: &str) -> Result<TypedTransaction, Refusal> {
        let typed = self.typed_by_owner(transaction_id).await?;
        self.account_service
            .ensure_not_archived(&typed.transaction.account_id)
            .await
            .map_err(|error| refusal_from_account(&error))?;
        ensure_part_of_nothing(&typed.transaction)?;
        Ok(typed)
    }

    /// AGT-080 — removes a transaction the owner typed, on the owner's answer, through the
    /// deletion of the window (TRX-034): refused as `typed_alone` refuses, with
    /// `TransactionChanged` when it no longer stands as the owner was shown it, or as the
    /// deletion refuses.
    pub async fn remove_typed_by_owner(
        &self,
        transaction_id: &str,
        shown: &AsShown,
    ) -> Result<Transaction, Refusal> {
        let typed = self.typed_alone(transaction_id).await?;
        if !shown.stands(&typed.transaction) {
            return Err(transaction_changed());
        }
        self.cancel_transaction(&typed.transaction.account_id, &typed.transaction.id)
            .await
            .map_err(|error| refusal_from_account(&error))?;
        Ok(typed.transaction)
    }

    /// AGT-087 — what an agent asks to change of a transaction the owner typed, checked
    /// before the owner is asked: refused as `typed_by_owner` refuses, for an argument its
    /// type does not take, and as the window's correction refuses, with nothing written.
    pub async fn ask_change_of_typed(
        &self,
        transaction_id: &str,
        change: Change,
    ) -> Result<ChangeAsked, Refusal> {
        if change == Change::default() {
            return Err(Refusal {
                code: "MissingArgument".to_string(),
                message: "nothing to change: give what changes".to_string(),
            });
        }
        let typed = self.typed_by_owner(transaction_id).await?;
        let stored = &typed.transaction;
        // ACC-061 — an archived account refuses before anything the change asks.
        self.account_service
            .ensure_not_archived(&stored.account_id)
            .await
            .map_err(|error| refusal_from_account(&error))?;
        ensure_part_of_nothing(stored)?;
        let fields = change_fields(stored, &change, None, false)?;
        let becomes = self
            .preview_corrected(&stored.account_id, &stored.id, fields.clone())
            .await
            .map_err(|error| refusal_from_account(&error))?;
        let becomes = becomes.transaction;
        if unchanged(&becomes, stored) {
            return Err(Refusal {
                code: "MissingArgument".to_string(),
                message: "nothing to change: what was given is what the transaction holds"
                    .to_string(),
            });
        }
        Ok(ChangeAsked {
            typed,
            becomes,
            fields,
        })
    }

    /// AGT-088 — changes a transaction the owner typed, on the owner's answer, through the
    /// correction of the window (TRX-031): refused as `typed_by_owner` refuses, with
    /// `TransactionChanged` when it no longer stands as the owner was shown it, or as the
    /// correction refuses.
    pub async fn change_typed_by_owner(
        &self,
        transaction_id: &str,
        shown: &AsShown,
        fields: CorrectionFields,
    ) -> Result<Transaction, Refusal> {
        let typed = self.typed_by_owner(transaction_id).await?;
        if !shown.stands_in_full(&typed.transaction) {
            return Err(transaction_changed());
        }
        self.correct_transaction(&typed.transaction.account_id, &typed.transaction.id, fields)
            .await
            .map_err(|error| refusal_from_account(&error))
    }
}
