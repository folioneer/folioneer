//! The replacement request (AGT-090 to AGT-093): what the owner is shown of the transactions
//! an agent asks to replace and of the transfer they become, and the request's wait for the
//! owner's answer.

use serde::Serialize;
use specta::Type;
use tokio::sync::oneshot;

use super::{RequestWithdrawal, TransactionShown, Waiting};
use crate::agent_connection::sessions::{AgentConnections, Granted, State};
use crate::context::account::TransferView;
use crate::use_cases::transaction::transfer::AskedReplacement;

/// An agent asking the owner to replace four transactions the owner typed with the transfer
/// they stand for (AGT-090).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct ReplacementRequest {
    /// Identifies the request in the owner's answer; removal, change and replacement
    /// requests share one order (AGT-091).
    pub id: u32,
    /// The session that asks.
    pub session: u32,
    /// The name of the agent that asks.
    pub client: String,
    /// When it asked, as an RFC 3339 timestamp in this computer's time.
    pub asked_at: String,
    /// The four as they stood when the agent asked: the sale, the withdrawal, the deposit,
    /// the purchase.
    pub transactions: Vec<ReplacedShown>,
    /// What is recorded in their place.
    pub transfer: ReplacedWith,
}

/// AGT-092 — one of the four a replacement removes, with what it moved, signed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct ReplacedShown {
    /// The transaction as it stood when the agent asked.
    pub transaction: TransactionShown,
    /// The quantity it moved into the holding, negative out of it, as decimal text; `None`
    /// for a transaction on the account's cash.
    pub holding_moved: Option<String>,
    /// The cash it moved into the account, negative out of it, in micro-units.
    pub cash_moved: i64,
}

/// AGT-091 / AGT-096 — what a replacement records, as the owner is shown it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind")]
pub(crate) enum ReplacedWith {
    /// The transfer four transactions become (AGT-091).
    Transfer(TransferShown),
    /// The cash transfer a withdrawal and a deposit become (AGT-096).
    CashTransfer(CashTransferShown),
}

/// AGT-096 — the cash transfer a withdrawal and a deposit become, as the owner is shown it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct CashTransferShown {
    /// The withdrawal's account's name.
    pub from_account: String,
    /// The deposit's account's name.
    pub to_account: String,
    /// Its date (YYYY-MM-DD): the deposit's.
    pub date: String,
    /// The amount sent, the withdrawal's, in the sending account's currency, in micro-units.
    pub amount_sent: i64,
    /// The sending account's currency.
    pub from_currency: String,
    /// The amount received, the deposit's, in the receiving account's currency, in
    /// micro-units; none between accounts of one currency.
    pub amount_received: Option<i64>,
    /// The rate the two imply, in micro-units; none between accounts of one currency.
    pub exchange_rate: Option<i64>,
    /// The receiving account's currency; the sending one's within one currency.
    pub to_currency: String,
}

/// AGT-091 — the transfer a replacement records, as the owner is shown it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub(crate) struct TransferShown {
    /// The sending account's name.
    pub from_account: String,
    /// The receiving account's name.
    pub to_account: String,
    /// Its date (YYYY-MM-DD): the sale's.
    pub date: String,
    /// The asset's name.
    pub asset_name: String,
    /// The asset's reference.
    pub asset_reference: String,
    /// The quantity sent, the sale's.
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub quantity_sent: i64,
    /// The quantity received, the purchase's.
    #[serde(serialize_with = "crate::shared::domain::quantity::as_text")]
    #[specta(type = String)]
    pub quantity_received: i64,
    /// The quantity not received, the fee in kind (TRF-021); `None` when all
    /// that is sent is received.
    #[serde(serialize_with = "crate::shared::domain::quantity::as_optional_text")]
    #[specta(type = Option<String>)]
    pub quantity_not_received: Option<i64>,
    /// The cost it moves, in the sending account's currency, in micro-units.
    pub cost: i64,
    /// The sending account's currency.
    pub from_currency: String,
    /// Its rate, in micro-units; none between accounts of one currency.
    pub exchange_rate: Option<i64>,
    /// The cost in the receiving account's currency, in micro-units; none between accounts
    /// of one currency.
    pub converted_cost: Option<i64>,
    /// The receiving account's currency; the sending one's within one currency.
    pub to_currency: String,
}

/// What became of a replacement request, as the agent that asked is told (AGT-090).
#[derive(Debug, Clone)]
pub(crate) enum ReplacementAnswer {
    /// The owner replaced the four: the transfer as it now stands (TRF-060).
    Replaced(Box<TransferView>),
    /// The owner refused, or the session ended before an answer.
    Refused,
    /// The owner said yes and nothing was replaced: the code and reason of why.
    NotReplaced {
        /// The code.
        code: String,
        /// The reason.
        message: String,
    },
}

/// A replacement request waiting for the owner's answer, with the transfer it records
/// (AGT-090).
pub(crate) type WaitingReplacement =
    Waiting<ReplacementRequest, ReplacementAnswer, AskedReplacement>;

impl State {
    fn withdraw_replacement(&mut self, request_id: u32) -> bool {
        let before = self.replacements.len();
        self.replacements
            .retain(|pending| pending.request.id != request_id);
        self.replacements.len() != before
    }
}

impl AgentConnections {
    /// AGT-090 / AGT-096 — the session `granted` asks the owner to replace the transactions
    /// `shown` with what `transfer` shows, and waits for the answer: `Refused` when
    /// the session is no longer open, or ends before an answer. `replacement` is what the
    /// yes records. A caller that stops waiting withdraws its request.
    pub(crate) async fn ask_replacement(
        &self,
        granted: &Granted,
        shown: Vec<ReplacedShown>,
        transfer: ReplacedWith,
        replacement: AskedReplacement,
    ) -> ReplacementAnswer {
        let (answer, answered) = oneshot::channel();
        let request_id = {
            let mut state = self.state();
            if !state.is_open(granted.session_id) {
                return ReplacementAnswer::Refused;
            }
            state.last_id = state.last_id.wrapping_add(1);
            let request = ReplacementRequest {
                id: state.last_id,
                session: granted.session_id,
                client: granted.client.clone(),
                asked_at: chrono::Local::now().to_rfc3339(),
                transactions: shown,
                transfer,
            };
            state.replacements.push(WaitingReplacement {
                request,
                held: replacement,
                answer,
            });
            state.last_id
        };
        self.notify();
        let _withdrawal = RequestWithdrawal {
            connections: self,
            request_id,
            withdraw: State::withdraw_replacement,
        };
        answered.await.unwrap_or(ReplacementAnswer::Refused)
    }

    /// AGT-091 — takes the replacement request the owner answered from those waiting; `None`
    /// when no such request waits. The window is told it is gone.
    pub(crate) fn take_replacement(&self, request_id: u32) -> Option<WaitingReplacement> {
        let taken = {
            let mut state = self.state();
            let position = state
                .replacements
                .iter()
                .position(|pending| pending.request.id == request_id);
            position.map(|position| state.replacements.remove(position))
        }?;
        self.notify();
        Some(taken)
    }

    /// The replacement requests waiting, oldest first (AGT-091).
    pub(crate) fn replacements(&self) -> Vec<ReplacementRequest> {
        self.state()
            .replacements
            .iter()
            .map(|pending| pending.request.clone())
            .collect()
    }
}
