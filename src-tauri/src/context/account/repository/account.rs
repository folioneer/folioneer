use anyhow::{Context, Result};
use sqlx::{Pool, Sqlite, SqliteConnection};
use std::str::FromStr;
use std::sync::Arc;

use super::fee_catch_up::upsert_position;
use super::transaction::{carried_lots_of, carried_lots_text, insert_agent_recording};
use crate::context::account::domain::{
    Account, AccountChange, AccountRepository, AgentRecording, CostBasisMethod, FeeCatchUpPosition,
    Holding, Transaction, TransactionType, WriteOffReason,
};
use crate::shared::domain::name::same_name;
use crate::shared::domain::{
    ChangeDraft, LogicalTimestamp, Operation, Origin, Rank, RecordIdentity, RecordKind,
};
use crate::shared::infrastructure::change_recorder::{
    ChangeRecorder, NoopChangeRecorder, RankColumns,
};
use crate::shared::infrastructure::uow::{begin_write, UnitOfWork};

#[derive(sqlx::FromRow)]
struct AccountRow {
    id: String,
    name: String,
    bank_name: String,
    currency: String,
    management_fees_enabled: i64,
    country: Option<String>,
    wrapper: Option<String>,
    cost_basis_method: String,
    /// PFL-061 — read as the default profile ('default-profile', DEFAULT_PROFILE_ID) when the
    /// profile it names was removed on another device; the stored value is left as it is.
    profile_id: String,
    holder: Option<String>,
}

impl From<AccountRow> for Account {
    fn from(row: AccountRow) -> Self {
        Account::restore(
            row.id,
            row.name,
            row.bank_name,
            row.currency,
            row.management_fees_enabled != 0,
        )
        .with_stored_classification(row.country, row.wrapper)
        .with_cost_basis_method(CostBasisMethod::from_stored(&row.cost_basis_method))
        .with_profile(row.profile_id)
        .with_holder(row.holder)
    }
}

#[derive(sqlx::FromRow)]
struct HoldingRow {
    id: String,
    account_id: String,
    asset_id: String,
    quantity: i64,
    average_price: i64,
    total_realized_pnl: i64,
    last_sold_date: Option<String>,
}

impl From<HoldingRow> for Holding {
    fn from(row: HoldingRow) -> Self {
        Holding::restore(
            row.id,
            row.account_id,
            row.asset_id,
            row.quantity,
            row.average_price,
            row.total_realized_pnl,
            row.last_sold_date,
        )
    }
}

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
    /// CBM-024 — the lots a transfer's side carries, as JSON; none when it carries none.
    carried_lots: Option<String>,
    /// SHX entity — the share exchange a part belongs to, and a received side's value.
    share_exchange_id: Option<String>,
    value_received: Option<i64>,
    spin_off_percentage: Option<i64>,
    operation_group_id: Option<String>,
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
            row.date,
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
        .with_own_figures(row.split_factor, row.dividend_amount)
        .with_carried_lots(carried_lots_of(row.carried_lots.as_deref())?)
        .with_share_exchange(row.share_exchange_id, row.value_received)
        .with_spin_off_percentage(row.spin_off_percentage)
        .with_operation_group_id(row.operation_group_id))
    }
}

/// SQLite implementation of the AccountRepository.
#[derive(Clone)]
pub struct SqliteAccountRepository {
    pool: Pool<Sqlite>,
    change_recorder: Arc<dyn ChangeRecorder>,
}

impl SqliteAccountRepository {
    /// Creates a new SqliteAccountRepository.
    pub fn new(pool: Pool<Sqlite>) -> Self {
        Self {
            pool,
            change_recorder: Arc::new(NoopChangeRecorder),
        }
    }

    /// Inserts a new account and records its creation for sync (CFR-014); with a mark,
    /// an agent created it (AGT-068).
    async fn insert_on(
        &self,
        db_tx: &mut SqliteConnection,
        account: &Account,
        mark: Option<AgentRecording>,
    ) -> Result<()> {
        let management_fees_enabled = account.management_fees_enabled as i64;
        let cost_basis_method = account.cost_basis_method.as_str();
        sqlx::query!(
            r#"INSERT INTO accounts (id, name, bank_name, currency, management_fees_enabled,
                                     country, wrapper, cost_basis_method, profile_id, holder)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
            account.id,
            account.name,
            account.bank_name,
            account.currency,
            management_fees_enabled,
            account.country,
            account.wrapper,
            cost_basis_method,
            account.profile_id,
            account.holder
        )
        .execute(&mut *db_tx)
        .await
        .with_context(|| format!("Failed to create account {}", account.name))?;
        let draft = ChangeDraft::new(
            RecordKind::Account,
            account_identity(&account.id),
            Operation::Created,
            Origin::User,
            None,
            Some(serde_json::to_string(account)?),
        );
        self.record_account(db_tx, &account.id, draft).await?;
        // AGT-068 — the mark is written with the account: neither exists without the other.
        if let Some(mark) = mark {
            sqlx::query!(
                r#"INSERT INTO agent_account_creations (account_id, agent, session, session_started_at)
                   VALUES (?, ?, ?, ?)"#,
                account.id,
                mark.agent,
                mark.session,
                mark.session_started_at
            )
            .execute(&mut *db_tx)
            .await
            .with_context(|| format!("Failed to mark account {} as an agent's", account.id))?;
        }
        Ok(())
    }

    /// Inserts a new account in a transaction of its own (`insert_on`).
    async fn insert(&self, account: Account) -> Result<Account> {
        let mut db_tx = begin_write(&self.pool)
            .await
            .context("Failed to begin DB transaction for account create")?;
        self.insert_on(&mut db_tx, &account, None).await?;
        db_tx
            .commit()
            .await
            .context("Failed to commit account create")?;
        Ok(account)
    }

    /// Attaches the change recorder every write appends through (SYN-020).
    pub fn with_change_recorder(mut self, change_recorder: Arc<dyn ChangeRecorder>) -> Self {
        self.change_recorder = change_recorder;
        self
    }

    async fn record_account(
        &self,
        conn: &mut SqliteConnection,
        account_id: &str,
        draft: ChangeDraft,
    ) -> Result<()> {
        let rank = self.change_recorder.record(conn, draft).await?;
        if let Some(rank) = rank {
            stamp_account_rank(conn, account_id, &rank).await?;
        }
        Ok(())
    }

    async fn record_transaction(
        &self,
        conn: &mut SqliteConnection,
        transaction_id: &str,
        draft: ChangeDraft,
    ) -> Result<()> {
        let rank = self.change_recorder.record(conn, draft).await?;
        if let Some(rank) = rank {
            stamp_transaction_rank(conn, transaction_id, &rank).await?;
        }
        Ok(())
    }

    /// Writes several accounts, and the marks of the transactions `marks` names, in one
    /// transaction.
    async fn write_all(
        &self,
        accounts: &mut [&mut Account],
        marks: Option<(&[String], &AgentRecording)>,
    ) -> Result<()> {
        let mut db_tx = begin_write(&self.pool)
            .await
            .context("Failed to begin DB transaction for a write of several accounts")?;
        for account in accounts.iter_mut() {
            self.persist_pending(&mut db_tx, account).await?;
        }
        if let Some((marked, mark)) = marks {
            for transaction_id in marked {
                insert_agent_recording(&mut *db_tx, transaction_id, mark).await?;
            }
        }
        db_tx
            .commit()
            .await
            .context("Failed to commit a write of several accounts")?;
        Ok(())
    }

    /// Writes the aggregate's pending changes on `conn`, each recorded through the change
    /// recorder, and clears them afterward.
    async fn persist_pending(
        &self,
        conn: &mut SqliteConnection,
        account: &mut Account,
    ) -> Result<()> {
        for change in account.pending_changes() {
            match change {
                AccountChange::TransactionInserted(tx) => {
                    insert_transaction(conn, tx).await?;
                    self.record_transaction_write(conn, tx, Operation::Created, Origin::User)
                        .await?;
                }
                AccountChange::TransactionGenerated(tx) => {
                    insert_transaction(conn, tx).await?;
                    self.record_transaction_write(
                        conn,
                        tx,
                        Operation::Created,
                        Origin::Application,
                    )
                    .await?;
                }
                AccountChange::TransactionUpdated(tx) => {
                    let tx_type = tx.transaction_type.to_string();
                    let write_off_reason = tx.write_off_reason.map(|reason| reason.to_string());
                    let carried_lots = carried_lots_text(&tx.carried_lots)?;
                    // created_at is immutable after creation (SEL-024)
                    sqlx::query!(
                        r#"UPDATE transactions SET account_id = ?, asset_id = ?, transaction_type = ?,
                               date = ?, quantity = ?, unit_price = ?, exchange_rate = ?, fees = ?,
                               total_amount = ?, note = ?, realized_pnl = ?, write_off_reason = ?,
                               transfer_id = ?, added_deposit = ?, split_factor = ?,
                               dividend_amount = ?, carried_lots = ?, share_exchange_id = ?,
                               value_received = ?, spin_off_percentage = ?, operation_group_id = ?
                           WHERE id = ?"#,
                        tx.account_id, tx.asset_id, tx_type, tx.date, tx.quantity,
                        tx.unit_price, tx.exchange_rate, tx.fees, tx.total_amount,
                        tx.note, tx.realized_pnl, write_off_reason, tx.transfer_id,
                        tx.added_deposit, tx.split_factor, tx.dividend_amount, carried_lots,
                        tx.share_exchange_id, tx.value_received, tx.spin_off_percentage,
                        tx.operation_group_id, tx.id
                    )
                    .execute(&mut *conn)
                    .await
                    .with_context(|| format!("Failed to update transaction {}", tx.id))?;
                    self.record_transaction_write(conn, tx, Operation::Updated, Origin::User)
                        .await?;
                }
                AccountChange::TransactionDeleted(id) => {
                    let based_on = current_transaction_timestamp(conn, id).await?;
                    let deleted = sqlx::query!(r#"DELETE FROM transactions WHERE id = ?"#, id)
                        .execute(&mut *conn)
                        .await
                        .with_context(|| format!("Failed to delete transaction {}", id))?;
                    if deleted.rows_affected() > 0 {
                        let draft = ChangeDraft::new(
                            RecordKind::Transaction,
                            transaction_identity(id),
                            Operation::Removed,
                            Origin::User,
                            based_on,
                            None,
                        );
                        self.change_recorder.record(&mut *conn, draft).await?;
                    }
                }
                AccountChange::MethodChanged(method) => {
                    let based_on = current_account_timestamp(conn, &account.id).await?;
                    let name = method.as_str();
                    sqlx::query!(
                        r#"UPDATE accounts SET cost_basis_method = ? WHERE id = ?"#,
                        name,
                        account.id
                    )
                    .execute(&mut *conn)
                    .await
                    .with_context(|| format!("Failed to change the method of {}", account.id))?;
                    let draft = ChangeDraft::new(
                        RecordKind::Account,
                        account_identity(&account.id),
                        Operation::Updated,
                        Origin::User,
                        based_on,
                        Some(serde_json::to_string(&*account)?),
                    );
                    self.record_account(conn, &account.id, draft).await?;
                }
                AccountChange::HoldingUpserted(h) => {
                    sqlx::query!(
                        r#"INSERT INTO holdings (id, account_id, asset_id, quantity, average_price,
                               total_realized_pnl, last_sold_date)
                           VALUES (?, ?, ?, ?, ?, ?, ?)
                           ON CONFLICT(account_id, asset_id) DO UPDATE SET
                               quantity = excluded.quantity,
                               average_price = excluded.average_price,
                               total_realized_pnl = excluded.total_realized_pnl,
                               last_sold_date = excluded.last_sold_date"#,
                        h.id,
                        h.account_id,
                        h.asset_id,
                        h.quantity,
                        h.average_price,
                        h.total_realized_pnl,
                        h.last_sold_date
                    )
                    .execute(&mut *conn)
                    .await
                    .with_context(|| {
                        format!(
                            "Failed to upsert holding for account {} asset {}",
                            h.account_id, h.asset_id
                        )
                    })?;
                }
                AccountChange::HoldingDeleted {
                    account_id,
                    asset_id,
                } => {
                    sqlx::query!(
                        r#"DELETE FROM holdings WHERE account_id = ? AND asset_id = ?"#,
                        account_id,
                        asset_id
                    )
                    .execute(&mut *conn)
                    .await
                    .with_context(|| {
                        format!(
                            "Failed to delete holding for account {} asset {}",
                            account_id, asset_id
                        )
                    })?;
                }
            }
        }
        account.pending_changes.clear();
        Ok(())
    }

    /// Records a transaction write through the change recorder.
    async fn record_transaction_write(
        &self,
        conn: &mut SqliteConnection,
        tx: &Transaction,
        operation: Operation,
        origin: Origin,
    ) -> Result<()> {
        let based_on = match operation {
            Operation::Created => None,
            Operation::Updated | Operation::Removed => {
                current_transaction_timestamp(conn, &tx.id).await?
            }
        };
        let draft = ChangeDraft::new(
            RecordKind::Transaction,
            transaction_identity(&tx.id),
            operation,
            origin,
            based_on,
            Some(serde_json::to_string(tx)?),
        );
        self.record_transaction(conn, &tx.id, draft).await
    }
}

fn account_identity(account_id: &str) -> RecordIdentity {
    RecordIdentity::canonical(RecordKind::Account, &[account_id])
}

fn transaction_identity(transaction_id: &str) -> RecordIdentity {
    RecordIdentity::canonical(RecordKind::Transaction, &[transaction_id])
}

async fn stamp_account_rank(
    conn: &mut SqliteConnection,
    account_id: &str,
    rank: &Rank,
) -> Result<()> {
    let columns = RankColumns::from(rank.clone());
    sqlx::query!(
        r#"UPDATE accounts SET sync_logical_timestamp = ?, sync_origin = ?, sync_device_id = ?
           WHERE id = ?"#,
        columns.logical_timestamp,
        columns.origin,
        columns.device_id,
        account_id
    )
    .execute(conn)
    .await
    .with_context(|| format!("Failed to stamp rank on account {}", account_id))?;
    Ok(())
}

async fn stamp_transaction_rank(
    conn: &mut SqliteConnection,
    transaction_id: &str,
    rank: &Rank,
) -> Result<()> {
    let columns = RankColumns::from(rank.clone());
    sqlx::query!(
        r#"UPDATE transactions SET sync_logical_timestamp = ?, sync_origin = ?, sync_device_id = ?
           WHERE id = ?"#,
        columns.logical_timestamp,
        columns.origin,
        columns.device_id,
        transaction_id
    )
    .execute(conn)
    .await
    .with_context(|| format!("Failed to stamp rank on transaction {}", transaction_id))?;
    Ok(())
}

/// CFR-011 — the logical timestamp of the account's current state, the `based_on` of the
/// next local change to it; `None` while the row has never been ranked.
async fn current_account_timestamp(
    conn: &mut SqliteConnection,
    account_id: &str,
) -> Result<Option<LogicalTimestamp>> {
    let stored = sqlx::query_scalar!(
        r#"SELECT sync_logical_timestamp AS "sync_logical_timestamp?: String" FROM accounts WHERE id = ?"#,
        account_id
    )
    .fetch_optional(conn)
    .await
    .with_context(|| format!("Failed to read the rank of account {}", account_id))?;
    Ok(stored
        .flatten()
        .and_then(|timestamp| LogicalTimestamp::from_wire(&timestamp)))
}

/// CFR-011 — the logical timestamp of the transaction's current state.
async fn current_transaction_timestamp(
    conn: &mut SqliteConnection,
    transaction_id: &str,
) -> Result<Option<LogicalTimestamp>> {
    let stored = sqlx::query_scalar!(
        r#"SELECT sync_logical_timestamp AS "sync_logical_timestamp?: String" FROM transactions WHERE id = ?"#,
        transaction_id
    )
    .fetch_optional(conn)
    .await
    .with_context(|| format!("Failed to read the rank of transaction {}", transaction_id))?;
    Ok(stored
        .flatten()
        .and_then(|timestamp| LogicalTimestamp::from_wire(&timestamp)))
}

async fn insert_transaction(conn: &mut SqliteConnection, tx: &Transaction) -> Result<()> {
    let tx_type = tx.transaction_type.to_string();
    let write_off_reason = tx.write_off_reason.map(|reason| reason.to_string());
    let carried_lots = carried_lots_text(&tx.carried_lots)?;
    sqlx::query!(
        r#"INSERT INTO transactions (id, account_id, asset_id, transaction_type, date, quantity,
               unit_price, exchange_rate, fees, total_amount, note, realized_pnl, created_at,
               write_off_reason, transfer_id, added_deposit, split_factor, dividend_amount,
               carried_lots, share_exchange_id, value_received, spin_off_percentage, operation_group_id)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
        tx.id,
        tx.account_id,
        tx.asset_id,
        tx_type,
        tx.date,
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

/// Loads the full aggregate on `conn`: account + all holdings + all transactions, the
/// transactions in the replay order every device shares (CFR-041).
async fn load_aggregate_on(conn: &mut SqliteConnection, id: &str) -> Result<Option<Account>> {
    let account_row = sqlx::query_as!(
        AccountRow,
        r#"SELECT id, name, bank_name, currency, management_fees_enabled, country, wrapper, cost_basis_method, COALESCE((SELECT p.id FROM profiles p WHERE p.id = accounts.profile_id), 'default-profile') AS "profile_id!: String", holder FROM accounts WHERE id = ?"#,
        id
    )
    .fetch_optional(&mut *conn)
    .await
    .with_context(|| format!("Failed to fetch account {}", id))?;

    let account_row = match account_row {
        Some(r) => r,
        None => return Ok(None),
    };

    let base = Account::from(account_row);

    let holding_rows = sqlx::query_as!(
        HoldingRow,
        r#"SELECT id, account_id, asset_id, quantity, average_price, total_realized_pnl, last_sold_date
           FROM holdings WHERE account_id = ?"#,
        id
    )
    .fetch_all(&mut *conn)
    .await
    .with_context(|| format!("Failed to fetch holdings for account {}", id))?;

    let tx_rows = sqlx::query_as!(
        TransactionRow,
        r#"SELECT id, account_id, asset_id, transaction_type, date, quantity, unit_price,
                  exchange_rate, fees, total_amount, note, realized_pnl, created_at, write_off_reason, transfer_id,
                  added_deposit AS "added_deposit: bool", split_factor, dividend_amount, carried_lots, share_exchange_id, value_received, spin_off_percentage, operation_group_id
           FROM transactions WHERE account_id = ?
           ORDER BY date ASC, created_at ASC, id ASC"#,
        id
    )
    .fetch_all(&mut *conn)
    .await
    .with_context(|| format!("Failed to fetch transactions for account {}", id))?;

    let holdings = holding_rows.into_iter().map(Holding::from).collect();
    let transactions = tx_rows
        .into_iter()
        .map(Transaction::try_from)
        .collect::<Result<Vec<_>>>()?;

    Ok(Some(
        Account::restore_with_positions(
            base.id,
            base.name,
            base.bank_name,
            base.currency,
            base.management_fees_enabled,
            holdings,
            transactions,
        )
        .with_stored_classification(base.country, base.wrapper)
        .with_cost_basis_method(base.cost_basis_method)
        .with_profile(base.profile_id)
        .with_holder(base.holder),
    ))
}

/// `AccountRepository::find_by_name` on `executor` — the pool, or a unit of work's connection.
async fn account_by_name<'e>(
    executor: impl sqlx::Executor<'e, Database = Sqlite>,
    name: &str,
    profile_id: &str,
) -> Result<Option<Account>> {
    // PFL-022 — a name is unique within its profile; compared here, case ignored for every
    // letter (ACC-003).
    let rows = sqlx::query_as!(
        AccountRow,
        r#"SELECT id, name, bank_name, currency, management_fees_enabled, country, wrapper, cost_basis_method, COALESCE((SELECT p.id FROM profiles p WHERE p.id = accounts.profile_id), 'default-profile') AS "profile_id!: String", holder FROM accounts WHERE COALESCE((SELECT p.id FROM profiles p WHERE p.id = accounts.profile_id), 'default-profile') = ?"#,
        profile_id
    )
    .fetch_all(executor)
    .await
    .with_context(|| format!("Failed to find account by name {}", name))?;

    Ok(rows
        .into_iter()
        .find(|row| same_name(&row.name, name))
        .map(Account::from))
}

impl SqliteAccountRepository {
    /// An account's removal with its change, on `conn`.
    async fn delete_on(&self, conn: &mut SqliteConnection, id: &str) -> Result<()> {
        let based_on = current_account_timestamp(&mut *conn, id).await?;
        let deleted = sqlx::query!(r#"DELETE FROM accounts WHERE id = ?"#, id)
            .execute(&mut *conn)
            .await
            .with_context(|| format!("Failed to delete account {}", id))?;
        if deleted.rows_affected() > 0 {
            let draft = ChangeDraft::new(
                RecordKind::Account,
                account_identity(id),
                Operation::Removed,
                Origin::User,
                based_on,
                None,
            );
            self.change_recorder.record(&mut *conn, draft).await?;
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl AccountRepository for SqliteAccountRepository {
    async fn get_all(&self) -> Result<Vec<Account>> {
        let rows = sqlx::query_as!(
            AccountRow,
            r#"SELECT id, name, bank_name, currency, management_fees_enabled, country, wrapper, cost_basis_method, COALESCE((SELECT p.id FROM profiles p WHERE p.id = accounts.profile_id), 'default-profile') AS "profile_id!: String", holder FROM accounts"#
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| "Failed to fetch accounts")?;

        Ok(rows.into_iter().map(Account::from).collect())
    }

    async fn get_by_id(&self, id: &str) -> Result<Option<Account>> {
        let row = sqlx::query_as!(
            AccountRow,
            r#"SELECT id, name, bank_name, currency, management_fees_enabled, country, wrapper, cost_basis_method, COALESCE((SELECT p.id FROM profiles p WHERE p.id = accounts.profile_id), 'default-profile') AS "profile_id!: String", holder FROM accounts WHERE id = ?"#,
            id
        )
        .fetch_optional(&self.pool)
        .await
        .with_context(|| format!("Failed to fetch account {}", id))?;

        Ok(row.map(Account::from))
    }

    async fn find_by_name(&self, name: &str, profile_id: &str) -> Result<Option<Account>> {
        account_by_name(&self.pool, name, profile_id).await
    }

    async fn find_by_name_in(
        &self,
        unit: &mut UnitOfWork,
        name: &str,
        profile_id: &str,
    ) -> Result<Option<Account>> {
        account_by_name(unit.connection(), name, profile_id).await
    }

    async fn create(&self, account: Account) -> Result<Account> {
        self.insert(account).await
    }

    async fn create_in(
        &self,
        unit: &mut UnitOfWork,
        account: &mut Account,
        mark: Option<AgentRecording>,
    ) -> Result<()> {
        let conn = unit.connection();
        self.insert_on(conn, account, mark).await?;
        self.persist_pending(conn, account).await
    }

    async fn agent_creations(&self) -> Result<Vec<(String, AgentRecording)>> {
        let rows = sqlx::query!(
            r#"SELECT account_id AS "account_id!: String", agent AS "agent!: String",
                      session AS "session!: String",
                      session_started_at AS "session_started_at!: String"
               FROM agent_account_creations"#
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to fetch the marks of accounts agents created")?;
        Ok(rows
            .into_iter()
            .map(|row| {
                (
                    row.account_id,
                    AgentRecording {
                        agent: row.agent,
                        session: row.session,
                        session_started_at: row.session_started_at,
                    },
                )
            })
            .collect())
    }

    async fn update(&self, account: Account) -> Result<Account> {
        let management_fees_enabled = account.management_fees_enabled as i64;
        let cost_basis_method = account.cost_basis_method.as_str();
        let mut db_tx = begin_write(&self.pool)
            .await
            .context("Failed to begin DB transaction for account update")?;
        let based_on = current_account_timestamp(&mut db_tx, &account.id).await?;
        let written = sqlx::query!(
            r#"UPDATE accounts
               SET name = ?, bank_name = ?, currency = ?, management_fees_enabled = ?,
                   country = ?, wrapper = ?, cost_basis_method = ?, profile_id = ?, holder = ?
               WHERE id = ?"#,
            account.name,
            account.bank_name,
            account.currency,
            management_fees_enabled,
            account.country,
            account.wrapper,
            cost_basis_method,
            account.profile_id,
            account.holder,
            account.id
        )
        .execute(&mut *db_tx)
        .await
        .with_context(|| format!("Failed to update account {}", account.id))?;
        if written.rows_affected() > 0 {
            let draft = ChangeDraft::new(
                RecordKind::Account,
                account_identity(&account.id),
                Operation::Updated,
                Origin::User,
                based_on,
                Some(serde_json::to_string(&account)?),
            );
            self.record_account(&mut db_tx, &account.id, draft).await?;
        }
        db_tx
            .commit()
            .await
            .context("Failed to commit account update")?;

        Ok(account)
    }

    async fn delete_in(&self, unit: &mut UnitOfWork, id: &str) -> Result<()> {
        self.delete_on(unit.connection(), id).await
    }

    async fn get_with_holdings_and_transactions(&self, id: &str) -> Result<Option<Account>> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .context("Failed to acquire a connection for the aggregate load")?;
        load_aggregate_on(&mut conn, id).await
    }

    async fn save(&self, account: &mut Account) -> Result<()> {
        let mut db_tx = begin_write(&self.pool)
            .await
            .context("Failed to begin DB transaction for account save")?;
        self.persist_pending(&mut db_tx, account).await?;
        db_tx
            .commit()
            .await
            .context("Failed to commit account save")?;
        Ok(())
    }

    async fn save_all<'a>(&self, accounts: &mut [&'a mut Account]) -> Result<()> {
        self.write_all(accounts, None).await
    }

    async fn save_all_in<'a>(
        &self,
        unit: &mut UnitOfWork,
        accounts: &mut [&'a mut Account],
    ) -> Result<()> {
        let conn = unit.connection();
        for account in accounts.iter_mut() {
            self.persist_pending(conn, account).await?;
        }
        Ok(())
    }

    async fn save_all_marked<'a>(
        &self,
        accounts: &mut [&'a mut Account],
        marked: &[String],
        mark: &AgentRecording,
    ) -> Result<()> {
        self.write_all(accounts, Some((marked, mark))).await
    }

    async fn save_all_with_cursor<'a>(
        &self,
        accounts: &mut [&'a mut Account],
        position: &FeeCatchUpPosition,
    ) -> Result<()> {
        let mut db_tx = begin_write(&self.pool)
            .await
            .context("Failed to begin DB transaction for a generated deduction")?;
        for account in accounts.iter_mut() {
            self.persist_pending(&mut db_tx, account).await?;
        }
        upsert_position(&mut db_tx, position).await?;
        db_tx
            .commit()
            .await
            .context("Failed to commit a generated deduction and its cursor")
    }

    async fn share_exchange_account(&self, share_exchange_id: &str) -> Result<Option<String>> {
        sqlx::query_scalar!(
            r#"SELECT account_id AS "account_id!" FROM transactions
               WHERE share_exchange_id = ? LIMIT 1"#,
            share_exchange_id
        )
        .fetch_optional(&self.pool)
        .await
        .with_context(|| {
            format!(
                "Failed to read the account of share exchange {}",
                share_exchange_id
            )
        })
    }

    async fn transfer_accounts(&self, transfer_id: &str) -> Result<Vec<String>> {
        let rows = sqlx::query_scalar!(
            r#"SELECT account_id AS "account_id!" FROM transactions
               WHERE transfer_id = ?
               GROUP BY account_id
               ORDER BY MAX(CASE transaction_type WHEN 'TransferIn' THEN 1 ELSE 0 END)"#,
            transfer_id
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| format!("Failed to read the accounts of transfer {}", transfer_id))?;
        Ok(rows)
    }

    async fn profile_in_use(&self) -> Result<String> {
        super::profile::profile_in_use(&self.pool).await
    }

    async fn profile_for_new_account(&self, given: Option<String>) -> Result<Option<String>> {
        let row = match given {
            Some(id) => sqlx::query!(r#"SELECT id AS "id!" FROM profiles WHERE id = ?"#, id)
                .fetch_optional(&self.pool)
                .await
                .context("Failed to read the profile given")?
                .map(|row| row.id),
            None => Some(self.profile_in_use().await?),
        };
        Ok(row)
    }

    async fn remove_profile(&self, conn: &mut SqliteConnection, id: &str) -> Result<()> {
        // PFL-011 — the default profile ('default-profile', DEFAULT_PROFILE_ID) is never removed;
        // its accounts left behind read as the default one (PFL-061).
        sqlx::query!(
            "DELETE FROM profiles WHERE id = ? AND id != 'default-profile'",
            id
        )
        .execute(conn)
        .await
        .context("Failed to remove profile")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::account::domain::Account;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn make_pool() -> Pool<Sqlite> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        pool
    }

    async fn seed_asset(pool: &Pool<Sqlite>, id: &str) {
        sqlx::query!(
            "INSERT INTO assets (id, name, reference, asset_class, currency, risk_level, category_id, is_archived)
             VALUES (?, 'Test Asset', 'REF', 'Stocks', 'EUR', 3, 'default-uncategorized', 0)",
            id,
        )
        .execute(pool)
        .await
        .expect("seed asset");
    }

    fn new_account() -> Account {
        Account::new(
            "CTO".to_string(),
            "Boursorama".to_string(),
            "EUR".to_string(),
            false,
        )
        .unwrap()
    }

    // CFR-041 — transactions load in `date, created_at, id` order: two transactions dated
    // and created identically load in id order (the total-order fix this PR adds).
    #[tokio::test]
    async fn get_with_holdings_and_transactions_orders_by_date_created_at_id() {
        let pool = make_pool().await;
        let setup_repo = SqliteAccountRepository::new(pool.clone());
        let account = new_account();
        setup_repo.create(account.clone()).await.unwrap();
        seed_asset(&pool, "asset-1").await;

        // Same date, same created_at — only `id` decides the order (CFR-041).
        for id in ["tx-b", "tx-a"] {
            sqlx::query!(
                r#"INSERT INTO transactions (id, account_id, asset_id, transaction_type, date, quantity,
                       unit_price, exchange_rate, fees, total_amount, note, realized_pnl, created_at)
                   VALUES (?, ?, 'asset-1', 'Purchase', '2026-08-20', 10, 100000000, 1000000, 0, 1000000000, NULL, NULL, '2026-08-20T00:00:00Z')"#,
                id,
                account.id,
            )
            .execute(&pool)
            .await
            .unwrap();
        }

        let loaded = setup_repo
            .get_with_holdings_and_transactions(&account.id)
            .await
            .unwrap()
            .unwrap();
        let ids: Vec<&str> = loaded.transactions.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["tx-a", "tx-b"],
            "CFR-041: equal date and created_at fall back to transaction id order"
        );
    }
}
