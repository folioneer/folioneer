//! HNO-040 — the holding notes an account's details show.

use std::collections::HashMap;
use std::sync::Arc;

use super::AccountDetailsUseCase;
use crate::context::account::{AccountError, HoldingNote, HoldingNoteService};

impl AccountDetailsUseCase {
    /// The use case showing the holdings' notes (HNO-040).
    pub fn with_holding_notes(mut self, holding_notes: Arc<HoldingNoteService>) -> Self {
        self.holding_notes = Some(holding_notes);
        self
    }

    /// The account's note on each asset; none for a use case built without the notes.
    pub(super) async fn notes_of(
        &self,
        account_id: &str,
    ) -> Result<HashMap<String, HoldingNote>, AccountError> {
        let Some(holding_notes) = self.holding_notes.as_deref() else {
            return Ok(HashMap::new());
        };
        Ok(holding_notes
            .get_holding_notes(account_id)
            .await?
            .into_iter()
            .map(|note| (note.asset_id.clone(), note))
            .collect())
    }
}
