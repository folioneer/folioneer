//! Transactions of two accounts replaced with the transfer they were, in one write (AGT-090 to
//! AGT-093).

use super::transfer::StagedTransfer;
use super::transfer::TransferPreview;
use super::transfer::{stage_on, TransferFigures};
use super::{save_accounts_marked, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{AgentRecording, Transaction, TransactionType};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;
use uuid::Uuid;

impl AccountService {
    /// AGT-091 — both accounts with the transactions `replaced` taken out and a new transfer
    /// placed from `figures` in their stead, the cash replayed, checked as TRF-010 to TRF-022,
    /// CSH-080 and DIV-045 check them; nothing written. No state between the two is checked: the
    /// accounts stand as if the transfer had been recorded instead from the start. Also
    /// answers the four as they were stored, in the order of `replaced`.
    async fn stage_replacement(
        &self,
        replaced: &[String],
        from_account_id: &str,
        to_account_id: &str,
        figures: TransferFigures,
    ) -> Result<(StagedTransfer, Vec<Transaction>), AccountError> {
        let (mut sending, mut receiving) = self
            .loaded_transfer_ends(from_account_id, to_account_id)
            .await?;
        if from_account_id == to_account_id {
            return Err(AccountError::TransferToSameAccount);
        }
        let stored = replaced
            .iter()
            .map(|id| {
                sending
                    .transactions
                    .iter()
                    .chain(&receiving.transactions)
                    .find(|t| &t.id == id)
                    .cloned()
                    .ok_or(AccountError::TransactionNotFound)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let (sending_before, receiving_before) =
            (sending.transactions.clone(), receiving.transactions.clone());
        // DIV-045 — what the replaced purchase made held counts: the dividends unheld are
        // read before anything is taken out.
        let asset_id = figures.asset_id.clone();
        let unheld = (
            sending.dividends_before_holding(&asset_id),
            receiving.dividends_before_holding(&asset_id),
        );
        let ids_in = |account_id: &str| -> Vec<String> {
            stored
                .iter()
                .filter(|t| t.account_id == account_id)
                .map(|t| t.id.clone())
                .collect()
        };
        sending
            .take_out(&ids_in(from_account_id))
            .map_err(to_holding_tx_error)?;
        receiving
            .take_out(&ids_in(to_account_id))
            .map_err(to_holding_tx_error)?;
        let transfer_id = Uuid::new_v4().to_string();
        let mut staged = stage_on(&transfer_id, sending, receiving, figures)?;
        staged.sending.settle_cash().map_err(to_holding_tx_error)?;
        staged
            .receiving
            .settle_cash()
            .map_err(to_holding_tx_error)?;
        staged
            .sending
            .ensure_paid_after_holding(&asset_id, &unheld.0)?;
        staged
            .receiving
            .ensure_paid_after_holding(&asset_id, &unheld.1)?;
        staged.sending_before = sending_before;
        staged.receiving_before = receiving_before;
        Ok((staged, stored))
    }

    /// AGT-090 — what replacing the transactions `replaced` with a transfer would make of its
    /// two accounts: the checks of `replace_with_transfer`, nothing written.
    #[allow(clippy::too_many_arguments, reason = "the fields of a transfer")]
    pub async fn preview_replacement(
        &self,
        replaced: &[String],
        from_account_id: &str,
        to_account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity_sent: i64,
        quantity_received: i64,
        exchange_rate: i64,
    ) -> Result<TransferPreview, AccountError> {
        let (staged, _) = self
            .stage_replacement(
                replaced,
                from_account_id,
                to_account_id,
                TransferFigures {
                    asset_id,
                    date,
                    quantity_sent,
                    quantity_received,
                    exchange_rate,
                    note: None,
                },
            )
            .await?;
        staged.into_preview(&*self.account_repo).await
    }

    /// AGT-091 / AGT-093 — replaces the transactions `shown` with a transfer in one write, as
    /// `stage_replacement` stages it, only while each stands as it was shown and the
    /// transfer moves `cost_shown`; `None` when not, nothing written. With `mark`, the
    /// transfer's parts are an agent's, marked in the same write (AGT-045).
    #[allow(clippy::too_many_arguments, reason = "the fields of a transfer")]
    pub async fn replace_with_transfer(
        &self,
        shown: &[Transaction],
        from_account_id: &str,
        to_account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity_sent: i64,
        quantity_received: i64,
        exchange_rate: i64,
        cost_shown: i64,
        mark: Option<&AgentRecording>,
    ) -> Result<Option<Vec<Transaction>>, AccountError> {
        info!(target: BACKEND, from = %from_account_id, to = %to_account_id, asset_id = %asset_id, "replace_with_transfer");
        let replaced: Vec<String> = shown.iter().map(|t| t.id.clone()).collect();
        let (mut staged, stored) = self
            .stage_replacement(
                &replaced,
                from_account_id,
                to_account_id,
                TransferFigures {
                    asset_id,
                    date,
                    quantity_sent,
                    quantity_received,
                    exchange_rate,
                    note: None,
                },
            )
            .await?;
        let cost = staged
            .parts
            .iter()
            .find(|t| t.transaction_type == TransactionType::TransferOut)
            .map_or(0, |t| t.total_amount);
        let stands = stored
            .iter()
            .zip(shown)
            .all(|(stored, shown)| stored.stands_as(shown));
        if !stands || cost != cost_shown {
            return Ok(None);
        }
        let ids: Vec<String> = staged.parts.iter().map(|part| part.id.clone()).collect();
        let mut written = vec![&mut staged.sending, &mut staged.receiving];
        save_accounts_marked(
            &*self.account_repo,
            &mut written,
            mark.map(|mark| (ids.as_slice(), mark)),
        )
        .await?;
        self.emit_transaction_updated();
        Ok(Some(staged.parts))
    }
}

#[cfg(test)]
#[path = "transfer_replacement_tests.rs"]
mod tests;
