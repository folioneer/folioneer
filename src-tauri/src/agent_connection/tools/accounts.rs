//! The accounts an agent lists (AGT-040) and creates (AGT-068), and the ones it asks the owner to
//! archive or to unarchive (AGT-110).

use std::sync::Arc;

use serde_json::Value;

use super::{
    as_json, code_of, kept_text, optional_flag, optional_kept_text, portfolio_unreadable,
    session_limit_reached, text, unreadable, AgentTools, Refusal, ACCOUNT_TEXT_LENGTH,
};
use crate::agent_connection::requests::{AccountShown, ArchivingAnswer};
use crate::agent_connection::sessions::Granted;
use crate::agent_connection::under_way::spawn_until_recorded;
use crate::context::account::{Account, AccountError, AgentRecording, CostBasisMethod};
use crate::core::BACKEND;
use crate::use_cases::portfolio::account_creation::AccountAskedByAgent;
use crate::use_cases::shared::name_lookup::find_account_by_name;
use crate::use_cases::transaction::shared::{refusal_from_account, refusal_from_lookup};

/// An account as a tool names it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
struct AccountRow {
    name: String,
    currency: String,
    /// ACC-042 — the account's country: its own, or the portfolio's.
    country: String,
    /// ACC-042 — its wrapper's identifier, or none.
    wrapper: Option<String>,
    /// AGT-102 — whose name it is in, or none (ACC-050).
    holder: Option<String>,
    /// AGT-040 — its cost basis method (CBM-010).
    cost_basis_method: CostBasisMethod,
    /// AGT-040 — its management-fees parameter (FEE-075), under the name `add_account` takes.
    management_fees: bool,
    /// AGT-040 — whether it is archived (ACC-065).
    archived: bool,
}

impl AccountRow {
    /// The account as an AI agent reads it, its country its own or the portfolio's (ACC-041).
    fn of(account: Account, portfolio_country: &str) -> Self {
        Self {
            archived: account.archived,
            country: account.effective_country(portfolio_country).to_string(),
            name: account.name,
            currency: account.currency,
            wrapper: account.wrapper,
            holder: account.holder,
            cost_basis_method: account.cost_basis_method,
            management_fees: account.management_fees_enabled,
        }
    }
}

/// AGT-040 — the account summaries, or an account's details, as an agent reads them: the mark
/// of an account an agent created (AGT-069) is the window's, and names a session's key no agent
/// is given.
pub(super) fn without_creators(mut read: Value) -> Value {
    if let Some(details) = read.as_object_mut() {
        details.remove("created_by");
    }
    if let Some(rows) = read.get_mut("summaries").and_then(Value::as_array_mut) {
        for row in rows.iter_mut().filter_map(Value::as_object_mut) {
            row.remove("created_by");
        }
    }
    read
}

impl AgentTools {
    /// AGT-040 — the accounts by name, archived or not.
    pub(super) async fn list_accounts(&self) -> Result<Value, Refusal> {
        let accounts = self
            .account_service
            .get_all_by_name()
            .await
            .map_err(|error| unreadable("list_accounts", &error))?;
        let portfolio_country = self
            .account_service
            .portfolio_country()
            .await
            .map_err(|error| unreadable("list_accounts", &error))?;
        let rows: Vec<AccountRow> = accounts
            .into_iter()
            .map(|account| AccountRow::of(account, &portfolio_country))
            .collect();
        as_json(&rows)
    }

    /// AGT-068 / AGT-069 — creates an account through the rules of the window, marked with
    /// the agent and its session. It takes a place of the session's limit (AGT-047) and the
    /// window is told.
    pub(super) async fn add_account(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let name = kept_text(arguments, "name", ACCOUNT_TEXT_LENGTH)?;
        let currency = kept_text(arguments, "currency", ACCOUNT_TEXT_LENGTH)?;
        let bank_name = optional_kept_text(arguments, "bank", ACCOUNT_TEXT_LENGTH)?;
        let country = optional_kept_text(arguments, "country", ACCOUNT_TEXT_LENGTH)?;
        let wrapper = optional_kept_text(arguments, "wrapper", ACCOUNT_TEXT_LENGTH)?;
        let management_fees = optional_flag(arguments, "management_fees")?;
        if !granted.may_record_one_more() {
            return Err(session_limit_reached());
        }
        // ACC-041 — read before the creation, so a created account is never answered as refused.
        let portfolio_country = self
            .account_service
            .portfolio_country()
            .await
            .map_err(|error| unreadable("add_account", &error))?;
        let mark = AgentRecording {
            agent: granted.client.clone(),
            session: granted.key.clone(),
            session_started_at: granted.started_at.clone(),
        };
        // As a recording (AGT-049, AGT-086): once started, the creation runs to its end.
        let creation = Arc::clone(&self.creation);
        let created = spawn_until_recorded(async move {
            creation
                .create_by_agent(
                    AccountAskedByAgent {
                        name,
                        bank_name: bank_name.unwrap_or_default(),
                        currency,
                        country,
                        wrapper,
                        management_fees_enabled: management_fees,
                    },
                    mark,
                )
                .await
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent creating an account: the task ended early");
            portfolio_unreadable()
        })?
        .map_err(|error| {
            let code = code_of(&error);
            if matches!(error, AccountError::DatabaseError) {
                tracing::error!(target: BACKEND, session = granted.session_id, "agent creating an account: the portfolio could not be read or written");
            }
            Refusal {
                message: match error {
                    AccountError::NameAlreadyExists => {
                        "the portfolio already has an account of this name".to_string()
                    }
                    // ACC-064 — the name stays taken by an archived account.
                    AccountError::NameOfArchivedAccount => {
                        "the portfolio already has an account of this name, which is archived"
                            .to_string()
                    }
                    AccountError::DatabaseError => {
                        "the portfolio could not be read or written".to_string()
                    }
                    _ => format!("refused by the rules ({code})"),
                },
                code,
            }
        })?;
        granted.count_recording();
        granted.count_account(created.name.clone());
        tracing::info!(target: BACKEND, session = granted.session_id, account = %created.id, "agent created an account");
        as_json(&serde_json::json!({
            "status": "created",
            "account": AccountRow::of(created, &portfolio_country),
        }))
    }

    /// AGT-110 — asks the owner to archive the account named, or to unarchive it when `archive`
    /// is false, and waits for the answer. Refused before anything is asked as the window's
    /// archiving is (ACC-060); an account already in the state asked for is answered so, and
    /// nothing is asked (ACC-063A).
    pub(super) async fn request_archiving(
        &self,
        granted: &Granted,
        arguments: &Value,
        archive: bool,
    ) -> Result<Value, Refusal> {
        let typed = text(arguments, "account")?;
        let account = find_account_by_name(&self.account_service, typed)
            .await
            .map_err(|error| Refusal::from(refusal_from_lookup(&error)))?;
        let (account_id, name) = (account.id.clone(), account.name.clone());
        let told = |status: &str| Ok(serde_json::json!({ "status": status, "account": name }));
        if account.archived == archive {
            return told(if archive {
                "already_archived"
            } else {
                "not_archived"
            });
        }
        let shown = self.shown_for_archiving(account, archive).await?;
        tracing::info!(target: BACKEND, session = granted.session_id, account = %account_id, archive, "agent asks to archive or unarchive an account");
        match self
            .connections
            .ask_archiving(granted, account_id, shown, archive)
            .await
        {
            ArchivingAnswer::Done => told(if archive { "archived" } else { "unarchived" }),
            ArchivingAnswer::Refused => Err(Refusal {
                code: "ArchivingRefused".to_string(),
                message: if archive {
                    "the owner did not archive this account".to_string()
                } else {
                    "the owner did not unarchive this account".to_string()
                },
            }),
            ArchivingAnswer::NotDone { code, message } => Err(Refusal { code, message }),
        }
    }

    /// AGT-111 — the account as the owner is shown it, refused when it is to be archived and
    /// still holds something (ACC-060).
    async fn shown_for_archiving(
        &self,
        account: Account,
        archive: bool,
    ) -> Result<AccountShown, Refusal> {
        let account_id = account.id.clone();
        if archive {
            self.account_service
                .ensure_archivable(&account_id)
                .await
                .map_err(|error| Refusal::from(refusal_from_account(&error)))?;
        }
        let tool = if archive {
            "request_archive_account"
        } else {
            "request_unarchive_account"
        };
        let latest_transaction = self
            .account_service
            .get_all_transactions_for_account(&account_id)
            .await
            .map_err(|error| unreadable(tool, &error))?
            .iter()
            .map(|transaction| transaction.date)
            .max();
        Ok(AccountShown {
            name: account.name,
            bank: Some(account.bank_name).filter(|bank| !bank.trim().is_empty()),
            latest_transaction,
        })
    }
}
