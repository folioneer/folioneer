//! AGT-072 — what a recording, a correction or a price would do, nothing written: each call is
//! read and previewed as its own tool reads and records it.

use serde_json::Value;

use crate::context::account::{TransactionType, TransactionView};
use crate::context::asset::preview_price_named;
use crate::use_cases::transaction::correction::preview_agent_correction;

use super::correction::CorrectionAsked;
use super::{
    as_json, cash, portfolio_unreadable, price_of, split, today, trade, AgentTools, Refusal,
};

/// AGT-072 — the calls `preview_recording` previews.
const PREVIEWED: [&str; 17] = [
    "record_purchase",
    "record_sale",
    "record_opening_balance",
    "record_split",
    "record_deposit",
    "record_withdrawal",
    "record_account_fee",
    "record_dividend",
    "record_return_of_capital",
    "record_free_shares",
    "record_write_off",
    "record_transfer",
    "record_cash_transfer",
    "record_share_exchange",
    "record_price",
    "record_fraction",
    "correct_recording",
];

impl AgentTools {
    /// AGT-072 — what a recording would do, nothing written: the recording tool's arguments
    /// read as that tool reads them, then the refusal the real call would give, or the
    /// transaction with no id and the account without it and with it.
    pub(super) async fn preview(&self, arguments: &Value) -> Result<Value, Refusal> {
        let previews = || format!("preview_recording previews {}", PREVIEWED.join(", "));
        let not_previewed = || Refusal {
            code: "InvalidArguments".to_string(),
            message: previews(),
        };
        let tool = arguments
            .get("tool")
            .and_then(Value::as_str)
            .filter(|tool| !tool.trim().is_empty())
            .ok_or_else(|| Refusal {
                code: "MissingArgument".to_string(),
                message: format!("tool is missing: {}", previews()),
            })?;
        if !PREVIEWED.contains(&tool) {
            return Err(not_previewed());
        }
        let inner = arguments.get("arguments").filter(|inner| inner.is_object());
        let Some(inner) = inner else {
            return Err(not_previewed());
        };
        if tool == "record_transfer" {
            return self.preview_transfer(inner).await;
        }
        if tool == "record_cash_transfer" {
            return self.preview_cash_transfer(inner).await;
        }
        if tool == "record_share_exchange" {
            return self.preview_share_exchange(inner).await;
        }
        if tool == "record_fraction" {
            return self.preview_fraction(inner).await;
        }
        if let Some((asked, fraction)) = split::asked_with_fraction(tool, inner)? {
            return self.preview_split_with_fraction(asked, fraction).await;
        }
        if tool == "record_price" {
            let previewed = preview_price_named(&*self.asset_service, price_of(inner)?, today())
                .await
                .map_err(Refusal::from)?;
            return as_json(&serde_json::json!({
                "status": "previewed",
                "price": previewed.price.price,
                "asset": previewed.price.asset_reference,
                "currency": previewed.price.currency,
                "replaces": previewed.replaced.map(|replaced| replaced.price),
            }));
        }
        let (previewed, keeps_its_id) = if tool == "correct_recording" {
            let CorrectionAsked {
                transaction_id,
                cash_transfer,
                change,
                reason,
            } = self.correction_asked(inner).await?;
            if let Some(transfer_id) = cash_transfer {
                return self
                    .preview_cash_transfer_correction(&transfer_id, change, reason)
                    .await;
            }
            let previewed =
                preview_agent_correction(&self.correction, &transaction_id, change, reason)
                    .await
                    .map_err(Refusal::from)?;
            (previewed, true)
        } else if let Some(asked) = trade::asked(tool, inner) {
            (self.preview_trade(asked?).await?, false)
        } else if let Some(way) = cash::way_of(tool) {
            (self.preview_cash(inner, way).await?, false)
        } else if tool == "record_account_fee" {
            (self.preview_account_fee(inner).await?, false)
        } else if tool == "record_dividend" {
            (self.preview_dividend(inner).await?, false)
        } else if tool == "record_return_of_capital" {
            (self.preview_return_of_capital(inner).await?, false)
        } else if tool == "record_write_off" {
            (self.preview_write_off(inner).await?, false)
        } else {
            let asked = split::asked(tool, inner).ok_or_else(not_previewed)??;
            (self.preview_split(asked).await?, false)
        };
        let mut transaction = serde_json::to_value(TransactionView::from(&previewed.transaction))
            .map_err(|_| portfolio_unreadable())?;
        // What it brings beyond the cost is read once it is recorded.
        if previewed.transaction.transaction_type == TransactionType::ReturnOfCapital {
            if let Some(beyond_cost) = transaction.get_mut("realized_pnl") {
                *beyond_cost = Value::Null;
            }
        }
        if !keeps_its_id {
            if let Some(id) = transaction.get_mut("id") {
                *id = Value::Null;
            }
        }
        as_json(&serde_json::json!({
            "status": "previewed",
            "transaction": transaction,
            "account": previewed.account_name,
            "currency": previewed.currency,
            "date": previewed.date,
            "before": previewed.before,
            "after": previewed.after,
        }))
    }
}
