use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{Pool, Sqlite, SqliteConnection};
use std::str::FromStr;

use super::date_in_row;
use crate::context::account::domain::{
    AgentRecording, CarriedLot, SessionRecording, Transaction, TransactionRepository,
    TransactionType, WriteOffReason,
};
use crate::shared::infrastructure::uow::UnitOfWork;

#[derive(sqlx::FromRow)]
struct TransactionRow {
    id: String,
    account_id: String,
    asset_id: String,
    transaction_type: String,
    date: String,
    quantity: i64,
    unit_price: i64,
    exchange_rate: i64,
    fees: i64,
    total_amount: i64,
    note: Option<String>,
    realized_pnl: Option<i64>,
    created_at: String,
    write_off_reason: Option<String>,
    transfer_id: Option<String>,
    added_deposit: bool,
    split_factor: Option<i64>,
    dividend_amount: Option<i64>,
    dividend_currency: Option<String>,
    /// ROC-010 — a return of capital's total received and the currency it was entered in.
    received_amount: Option<i64>,
    received_currency: Option<String>,
    /// CBM-024 — the lots a transfer's side carries, as JSON; none when it carries none.
    carried_lots: Option<String>,
    /// SHX entity — the share exchange a part belongs to, and a received side's value.
    share_exchange_id: Option<String>,
    value_received: Option<i64>,
    spin_off_percentage: Option<i64>,
    operation_group_id: Option<String>,
}

/// CBM-024 — the lots a stored side carries: none when the column is empty.
pub(super) fn carried_lots_of(raw: Option<&str>) -> Result<Vec<CarriedLot>> {
    raw.map(|text| {
        serde_json::from_str(text)
            .map_err(|e| anyhow::anyhow!("unreadable carried_lots in DB: {e}"))
    })
    .transpose()
    .map(Option::unwrap_or_default)
}

/// CBM-024 — the lots a side carries, as stored: none when it carries none.
pub(super) fn carried_lots_text(lots: &[CarriedLot]) -> Result<Option<String>> {
    if lots.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(lots)
        .map(Some)
        .map_err(|e| anyhow::anyhow!("carried_lots not written: {e}"))
}

impl TryFrom<TransactionRow> for Transaction {
    type Error = anyhow::Error;

    fn try_from(row: TransactionRow) -> Result<Self> {
        let transaction_type = TransactionType::from_str(&row.transaction_type).map_err(|_| {
            anyhow::anyhow!("unknown transaction_type in DB: '{}'", row.transaction_type)
        })?;
        let write_off_reason = row
            .write_off_reason
            .as_deref()
            .map(|raw| {
                WriteOffReason::from_str(raw)
                    .map_err(|_| anyhow::anyhow!("unknown write_off_reason in DB: '{}'", raw))
            })
            .transpose()?;
        Ok(Transaction::restore(
            row.id,
            row.account_id,
            row.asset_id,
            transaction_type,
            date_in_row(&row.date)?,
            row.quantity,
            row.unit_price,
            row.exchange_rate,
            row.fees,
            row.total_amount,
            row.note,
            row.realized_pnl,
            row.created_at,
        )
        .with_write_off_reason(write_off_reason)
        .with_transfer_id(row.transfer_id)
        .with_added_deposit(row.added_deposit)
        .with_split_factor(row.split_factor)
        .with_dividend(row.dividend_amount, row.dividend_currency)
        .with_received(row.received_amount, row.received_currency)
        .with_carried_lots(carried_lots_of(row.carried_lots.as_deref())?)
        .with_share_exchange(row.share_exchange_id, row.value_received)
        .with_spin_off_percentage(row.spin_off_percentage)
        .with_operation_group_id(row.operation_group_id))
    }
}

/// SQLite implementation of the TransactionRepository.
#[derive(Clone)]
pub struct SqliteTransactionRepository {
    pool: Pool<Sqlite>,
}

impl SqliteTransactionRepository {
    /// Creates a new SqliteTransactionRepository.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self { pool }
    }
}

/// AGT-045 — marks `transaction_id` as recorded by `recording`'s agent and session, on
/// `executor`: the pool, or the transaction that writes the transaction itself.
pub(crate) async fn insert_agent_recording<'e>(
    executor: impl sqlx::Executor<'e, Database = Sqlite>,
    transaction_id: &str,
    recording: &AgentRecording,
) -> Result<()> {
    sqlx::query!(
        r#"INSERT INTO agent_recordings (transaction_id, agent, session, session_started_at)
               VALUES (?, ?, ?, ?)
               ON CONFLICT(transaction_id) DO UPDATE SET
                   agent = excluded.agent,
                   session = excluded.session,
                   session_started_at = excluded.session_started_at"#,
        transaction_id,
        recording.agent,
        recording.session,
        recording.session_started_at
    )
    .execute(executor)
    .await
    .with_context(|| format!("Failed to mark transaction {transaction_id} as an agent's"))?;
    Ok(())
}

#[async_trait]
impl TransactionRepository for SqliteTransactionRepository {
    async fn get_by_id(&self, id: &str) -> Result<Option<Transaction>> {
        let row = sqlx::query_as!(
            TransactionRow,
            r#"SELECT id, account_id, asset_id, transaction_type, date, quantity, unit_price, exchange_rate, fees, total_amount, note, realized_pnl, created_at, write_off_reason, transfer_id, added_deposit AS "added_deposit: bool", split_factor, dividend_amount, dividend_currency, received_amount, received_currency, carried_lots, share_exchange_id, value_received, spin_off_percentage, operation_group_id FROM transactions WHERE id = ?"#,
            id
        )
        .fetch_optional(&self.pool)
        .await
        .with_context(|| format!("Failed to fetch transaction {}", id))?;

        Ok(row.map(Transaction::try_from).transpose()?)
    }

    async fn get_by_account_asset(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Vec<Transaction>> {
        let rows = sqlx::query_as!(
            TransactionRow,
            r#"SELECT id, account_id, asset_id, transaction_type, date, quantity, unit_price, exchange_rate, fees, total_amount, note, realized_pnl, created_at, write_off_reason, transfer_id, added_deposit AS "added_deposit: bool", split_factor, dividend_amount, dividend_currency, received_amount, received_currency, carried_lots, share_exchange_id, value_received, spin_off_percentage, operation_group_id
               FROM transactions
               WHERE account_id = ? AND asset_id = ?
               ORDER BY date ASC, created_at ASC, id ASC"#,
            account_id,
            asset_id
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| {
            format!(
                "Failed to fetch transactions for account {} asset {}",
                account_id, asset_id
            )
        })?;

        rows.into_iter()
            .map(Transaction::try_from)
            .collect::<Result<Vec<_>>>()
    }

    async fn get_all_for_account(&self, account_id: &str) -> Result<Vec<Transaction>> {
        let rows = sqlx::query_as!(
            TransactionRow,
            r#"SELECT id, account_id, asset_id, transaction_type, date, quantity, unit_price, exchange_rate, fees, total_amount, note, realized_pnl, created_at, write_off_reason, transfer_id, added_deposit AS "added_deposit: bool", split_factor, dividend_amount, dividend_currency, received_amount, received_currency, carried_lots, share_exchange_id, value_received, spin_off_percentage, operation_group_id
               FROM transactions
               WHERE account_id = ?
               ORDER BY date ASC, created_at ASC, id ASC"#,
            account_id
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| format!("Failed to fetch all transactions for account {}", account_id))?;

        rows.into_iter()
            .map(Transaction::try_from)
            .collect::<Result<Vec<_>>>()
    }

    async fn get_asset_ids_for_account(&self, account_id: &str) -> Result<Vec<String>> {
        let rows: Vec<String> = sqlx::query_scalar!(
            r#"SELECT DISTINCT asset_id as "asset_id: String" FROM transactions WHERE account_id = ? ORDER BY asset_id"#,
            account_id
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| format!("Failed to fetch asset IDs for account {}", account_id))?;

        Ok(rows)
    }

    async fn transfer_other_accounts(&self, account_id: &str) -> Result<Vec<(String, String)>> {
        let rows = sqlx::query!(
            r#"SELECT DISTINCT mine.transfer_id AS "transfer_id!: String",
                      other.account_id AS "account_id!: String"
               FROM transactions mine
               JOIN transactions other
                 ON other.transfer_id = mine.transfer_id AND other.account_id <> mine.account_id
               WHERE mine.account_id = ? AND mine.transfer_id IS NOT NULL"#,
            account_id
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| {
            format!("Failed to read the transfers' other accounts for account {account_id}")
        })?;
        Ok(rows
            .into_iter()
            .map(|row| (row.transfer_id, row.account_id))
            .collect())
    }

    async fn agent_recordings_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<(String, AgentRecording)>> {
        let rows = sqlx::query!(
            r#"SELECT r.transaction_id AS "transaction_id!: String", r.agent AS "agent!: String",
                      r.session AS "session!: String",
                      r.session_started_at AS "session_started_at!: String"
               FROM agent_recordings r
               JOIN transactions t ON t.id = r.transaction_id
               WHERE t.account_id = ?"#,
            account_id
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| format!("Failed to fetch agent recordings for account {account_id}"))?;
        Ok(rows
            .into_iter()
            .map(|row| {
                (
                    row.transaction_id,
                    AgentRecording {
                        agent: row.agent,
                        session: row.session,
                        session_started_at: row.session_started_at,
                    },
                )
            })
            .collect())
    }

    async fn agent_recording_of(&self, transaction_id: &str) -> Result<Option<AgentRecording>> {
        use sqlx::Row;
        let row = sqlx::query(
            "SELECT agent, session, session_started_at FROM agent_recordings WHERE transaction_id = ?",
        )
        .bind(transaction_id)
        .fetch_optional(&self.pool)
        .await
        .with_context(|| format!("Failed to fetch the mark of transaction {transaction_id}"))?;
        row.map(|row| {
            Ok(AgentRecording {
                agent: row.try_get("agent")?,
                session: row.try_get("session")?,
                session_started_at: row.try_get("session_started_at")?,
            })
        })
        .transpose()
    }

    async fn recorded_in_session(&self, session: &str) -> Result<Vec<SessionRecording>> {
        use sqlx::Row;
        let rows = sqlx::query(
            "SELECT t.id AS transaction_id, t.account_id AS account_id,
                    (t.transfer_id IS NOT NULL OR t.share_exchange_id IS NOT NULL)
                        AS removed_with_its_parts
             FROM agent_recordings r
             JOIN transactions t ON t.id = r.transaction_id
             WHERE r.session = ?
             ORDER BY t.created_at DESC, t.date DESC, t.id",
        )
        .bind(session)
        .fetch_all(&self.pool)
        .await
        .context("Failed to fetch what a session recorded")?;
        rows.into_iter()
            .map(|row| {
                Ok(SessionRecording {
                    transaction_id: row.try_get("transaction_id")?,
                    account_id: row.try_get("account_id")?,
                    removed_with_its_parts: row.try_get("removed_with_its_parts")?,
                })
            })
            .collect()
    }

    async fn delete_all_of_account_in(
        &self,
        unit: &mut UnitOfWork,
        account_id: &str,
    ) -> Result<()> {
        sqlx::query!("DELETE FROM transactions WHERE account_id = ?", account_id)
            .execute(unit.connection())
            .await
            .context("delete the account's transactions")?;
        Ok(())
    }

    async fn has_transactions_for_asset(&self, asset_id: &str) -> Result<bool> {
        let count: i64 = sqlx::query_scalar!(
            r#"SELECT COUNT(*) as "count: i64" FROM transactions WHERE asset_id = ? LIMIT 1"#,
            asset_id
        )
        .fetch_one(&self.pool)
        .await
        .with_context(|| format!("Failed to check transactions for asset {}", asset_id))?;

        Ok(count > 0)
    }

    async fn count_by_account(&self, account_id: &str) -> Result<u32> {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) as "count: i64" FROM transactions WHERE account_id = ?"#,
            account_id
        )
        .fetch_one(&self.pool)
        .await
        .with_context(|| format!("Failed to count transactions for account {}", account_id))?;

        Ok(count as u32)
    }
}

/// Inserts a new transaction.
pub(super) async fn insert_transaction(
    conn: &mut SqliteConnection,
    tx: &Transaction,
) -> Result<()> {
    let tx_type = tx.transaction_type.to_string();
    let write_off_reason = tx.write_off_reason.map(|reason| reason.to_string());
    let carried_lots = carried_lots_text(&tx.carried_lots)?;
    let date = crate::shared::domain::iso_date::iso_text(tx.date);
    sqlx::query!(
        r#"INSERT INTO transactions (id, account_id, asset_id, transaction_type, date, quantity,
               unit_price, exchange_rate, fees, total_amount, note, realized_pnl, created_at,
               write_off_reason, transfer_id, added_deposit, split_factor, dividend_amount, dividend_currency,
               received_amount, received_currency, carried_lots, share_exchange_id,
               value_received, spin_off_percentage, operation_group_id)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
        tx.id,
        tx.account_id,
        tx.asset_id,
        tx_type,
        date,
        tx.quantity,
        tx.unit_price,
        tx.exchange_rate,
        tx.fees,
        tx.total_amount,
        tx.note,
        tx.realized_pnl,
        tx.created_at,
        write_off_reason,
        tx.transfer_id,
        tx.added_deposit,
        tx.split_factor,
        tx.dividend_amount,
        tx.dividend_currency,
        tx.received_amount,
        tx.received_currency,
        carried_lots,
        tx.share_exchange_id,
        tx.value_received,
        tx.spin_off_percentage,
        tx.operation_group_id
    )
    .execute(conn)
    .await
    .with_context(|| format!("Failed to insert transaction {}", tx.id))?;
    Ok(())
}

/// Writes a stored transaction's fields; `created_at` stays.
pub(super) async fn update_transaction(
    conn: &mut SqliteConnection,
    tx: &Transaction,
) -> Result<()> {
    let tx_type = tx.transaction_type.to_string();
    let write_off_reason = tx.write_off_reason.map(|reason| reason.to_string());
    let carried_lots = carried_lots_text(&tx.carried_lots)?;
    let date = crate::shared::domain::iso_date::iso_text(tx.date);
    // created_at is immutable after creation (SEL-024)
    sqlx::query!(
        r#"UPDATE transactions SET account_id = ?, asset_id = ?, transaction_type = ?,
               date = ?, quantity = ?, unit_price = ?, exchange_rate = ?, fees = ?,
               total_amount = ?, note = ?, realized_pnl = ?, write_off_reason = ?,
               transfer_id = ?, added_deposit = ?, split_factor = ?,
               dividend_amount = ?, dividend_currency = ?, received_amount = ?, received_currency = ?,
               carried_lots = ?, share_exchange_id = ?, value_received = ?,
               spin_off_percentage = ?, operation_group_id = ?
           WHERE id = ?"#,
        tx.account_id,
        tx.asset_id,
        tx_type,
        date,
        tx.quantity,
        tx.unit_price,
        tx.exchange_rate,
        tx.fees,
        tx.total_amount,
        tx.note,
        tx.realized_pnl,
        write_off_reason,
        tx.transfer_id,
        tx.added_deposit,
        tx.split_factor,
        tx.dividend_amount,
        tx.dividend_currency,
        tx.received_amount,
        tx.received_currency,
        carried_lots,
        tx.share_exchange_id,
        tx.value_received,
        tx.spin_off_percentage,
        tx.operation_group_id,
        tx.id
    )
    .execute(conn)
    .await
    .with_context(|| format!("Failed to update transaction {}", tx.id))?;
    Ok(())
}

/// The transactions of the account `id`, in the replay order (TRX-036).
pub(super) async fn transactions_of(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<Vec<Transaction>> {
    let tx_rows = sqlx::query_as!(
        TransactionRow,
        r#"SELECT id, account_id, asset_id, transaction_type, date, quantity, unit_price,
                  exchange_rate, fees, total_amount, note, realized_pnl, created_at, write_off_reason, transfer_id,
                  added_deposit AS "added_deposit: bool", split_factor, dividend_amount, dividend_currency, received_amount, received_currency, carried_lots, share_exchange_id, value_received, spin_off_percentage, operation_group_id
           FROM transactions WHERE account_id = ?
           ORDER BY date ASC, created_at ASC, id ASC"#,
        id
    )
    .fetch_all(&mut *conn)
    .await
    .with_context(|| format!("Failed to fetch transactions for account {}", id))?;

    tx_rows.into_iter().map(Transaction::try_from).collect()
}
