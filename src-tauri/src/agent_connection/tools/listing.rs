//! AGT-070, AGT-076 — the transactions and the lots an agent lists, by the names of their
//! account and their asset.

use super::*;

impl AgentTools {
    /// AGT-076 — the lots of the account named's holding of the asset named.
    pub(super) async fn list_lots(&self, arguments: &Value) -> Result<Value, Refusal> {
        let read = self
            .listing
            .lots_named(text(arguments, "account")?, text(arguments, "asset")?)
            .await
            .map_err(Refusal::from)?;
        Ok(serde_json::json!({
            "status": "listed",
            "account": read.account_name,
            "asset": read.asset_reference,
            "cost_basis_method": read.lots.method,
            "lots": as_json(&read.lots.lots)?,
        }))
    }

    /// AGT-070 — the transactions of an account, one page at a time, each with who recorded
    /// it: the owner, an agent, or this session.
    pub(super) async fn list_transactions(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        // A date that is not text is refused, never read as no bound (AGT-043).
        let date = |name: &str| {
            optional_text(arguments, name).map_err(|_| Refusal {
                code: "InvalidDate".to_string(),
                message: format!("{name} is not a date written YYYY-MM-DD"),
            })
        };
        let asked = TransactionsAsked {
            account: text(arguments, "account")?.to_string(),
            asset: optional_text(arguments, "asset")?,
            from: date("from")?,
            to: date("to")?,
            kind: transaction_type(arguments)?,
            recorded_by: recorded_by(arguments, &granted.key)?,
            page: page(arguments)?,
        };
        let listed = self
            .listing
            .list_named(asked)
            .await
            .map_err(Refusal::from)?;
        let rows: Vec<Value> = listed
            .transactions
            .into_iter()
            .map(|row| {
                let transaction = row.transaction;
                // The words `recorded_by` filters with: no mark on this computer is the
                // owner's, this session's mark is `session`, any other `agent`.
                let recorded_by = match row.recorded_by {
                    None => serde_json::json!({ "by": "owner" }),
                    Some(mark) => serde_json::json!({
                        "by": if mark.session == granted.key { "session" } else { "agent" },
                        "agent": mark.agent,
                        "session_started_at": mark.session_started_at,
                    }),
                };
                // ROC-050 — a return of capital's raw values: what it stores beside its
                // figures, and what the replay computes at its place.
                let return_of_capital = row.return_of_capital.map(|computed| {
                    serde_json::json!({
                        "received_currency": transaction.received_currency,
                        "return_beyond_cost": transaction.realized_pnl.unwrap_or(0),
                        "quantity_held": computed.quantity_held,
                        "cost_before": computed.cost_before,
                        "cost_lowered": computed.cost_lowered,
                        "lots": computed.lots,
                    })
                });
                serde_json::json!({
                    "id": transaction.id,
                    "date": transaction.date,
                    "transaction_type": transaction.transaction_type,
                    "asset": row.asset_reference,
                    "quantity": transaction.quantity,
                    "unit_price": transaction.unit_price,
                    "total_amount": transaction.total_amount,
                    "fees": transaction.fees,
                    "exchange_rate": transaction.exchange_rate,
                    "note": transaction.note,
                    "write_off_reason": transaction.write_off_reason,
                    "operation_group_id": transaction.operation_group_id,
                    "return_of_capital": return_of_capital,
                    "recorded_by": recorded_by,
                })
            })
            .collect();
        Ok(serde_json::json!({
            "status": "listed",
            "account": listed.account_name,
            "currency": listed.currency,
            "total": listed.total,
            "page": listed.page,
            "pages": listed.pages,
            "transactions": rows,
        }))
    }
}

/// AGT-070 — `transaction_type` as one of the types a transaction has, case ignored.
fn transaction_type(arguments: &Value) -> Result<Option<TransactionType>, Refusal> {
    let Some(typed) = optional_text(arguments, "transaction_type")? else {
        return Ok(None);
    };
    TransactionType::named(&typed)
        .map(Some)
        .ok_or_else(|| Refusal {
            code: "InvalidArguments".to_string(),
            message: format!(
                "transaction_type is not one of {}",
                TransactionType::names().join(", ")
            ),
        })
}

/// AGT-070 — `recorded_by` as `owner`, `agent` or `session`, this session being `session`.
fn recorded_by(arguments: &Value, session: &str) -> Result<Option<RecordedBy>, Refusal> {
    let Some(typed) = optional_text(arguments, "recorded_by")? else {
        return Ok(None);
    };
    match typed.trim().to_lowercase().as_str() {
        "owner" => Ok(Some(RecordedBy::Owner)),
        "agent" => Ok(Some(RecordedBy::Agent)),
        "session" => Ok(Some(RecordedBy::Session(session.to_string()))),
        _ => Err(Refusal {
            code: "InvalidArguments".to_string(),
            message: "recorded_by is not one of owner, agent, session".to_string(),
        }),
    }
}
