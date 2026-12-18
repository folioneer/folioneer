use chrono::NaiveDate;

use super::error::TransferError;
use super::orchestrator::TransferUseCase;
use super::replacement::ReplacementError;
use crate::context::account::{
    AgentRecording, CashTransferFigures, Transaction, TransactionType, TransferPreview,
};

/// AGT-094 — the most days a deposit comes after the withdrawal it stands with.
pub const MOST_DAYS_APART: i64 = 5;

/// AGT-094 — how far, in percent, the rate a withdrawal and a deposit imply may stand from
/// the rate TRF-022 takes.
pub const RATE_TOLERANCE_PERCENT: i128 = 10;

/// One, in micro-units: the rate within one currency.
const ONE: i64 = 1_000_000;

/// AGT-094 / AGT-097 — a withdrawal and a deposit that record a cash transfer the two-step
/// way, in the order the owner is shown them.
#[derive(Debug, Clone)]
pub struct TwoSteps {
    /// The withdrawal, from the sending account.
    pub withdrawal: Transaction,
    /// The deposit, into the receiving account.
    pub deposit: Transaction,
}

impl TwoSteps {
    /// AGT-094 — `two` read as a cash transfer recorded the two-step way: a withdrawal from
    /// one account and a deposit into another, dated on the withdrawal's day or up to five
    /// days after it. Otherwise the reason, naming what the two lack.
    pub fn of(two: Vec<Transaction>) -> Result<Self, String> {
        let mut two = two;
        let mut take = |kind: TransactionType, name: &str| {
            let at = two.iter().position(|t| t.transaction_type == kind);
            at.map(|at| two.remove(at))
                .ok_or_else(|| format!("the two transactions hold no {name}"))
        };
        let withdrawal = take(TransactionType::Withdrawal, "withdrawal")?;
        let deposit = take(TransactionType::Deposit, "deposit")?;
        if withdrawal.account_id == deposit.account_id {
            return Err("the withdrawal and the deposit are in one account: a transfer moves cash to another".to_string());
        }
        let day = |t: &Transaction| NaiveDate::parse_from_str(&t.date, "%Y-%m-%d").ok();
        let days_apart = day(&deposit)
            .zip(day(&withdrawal))
            .map(|(deposit, withdrawal)| (deposit - withdrawal).num_days());
        match days_apart {
            Some(days) if days < 0 => {
                return Err("the deposit is dated before the withdrawal".to_string())
            }
            Some(days) if days > MOST_DAYS_APART => {
                return Err(format!(
                    "the deposit is more than {MOST_DAYS_APART} days after the withdrawal"
                ))
            }
            Some(_) => {}
            None => return Err("the withdrawal or the deposit has no readable date".to_string()),
        }
        Ok(Self {
            withdrawal,
            deposit,
        })
    }

    /// The ids of the two, in the order they are shown.
    pub fn ids(&self) -> Vec<String> {
        vec![self.withdrawal.id.clone(), self.deposit.id.clone()]
    }

    /// The two as they were shown, the withdrawal first.
    fn shown(&self) -> [Transaction; 2] {
        [self.withdrawal.clone(), self.deposit.clone()]
    }
}

/// AGT-095 — the cash transfer a withdrawal and a deposit become, checked on the two accounts
/// as they would stand, nothing written.
#[derive(Debug, Clone)]
pub struct CashReplacement {
    /// The two it replaces.
    pub steps: TwoSteps,
    /// The rate the two imply, kept on the transfer in: one within a currency.
    pub exchange_rate: i64,
    /// The two accounts without the two and with the transfer, and its sides.
    pub preview: TransferPreview,
}

impl TransferUseCase {
    /// AGT-094 / AGT-095 — the cash transfer `two` become: from the withdrawal's account to
    /// the deposit's, on the deposit's date, the withdrawal's amount sent and the deposit's
    /// received, at the rate they imply; checked as the window's cash transfer is on the
    /// accounts without the two, nothing written.
    pub async fn ask_cash_replacement(
        &self,
        two: Vec<Transaction>,
    ) -> Result<CashReplacement, ReplacementError> {
        let steps = TwoSteps::of(two).map_err(ReplacementError::NotATransfer)?;
        let exchange_rate = self.implied_rate(&steps).await?;
        let preview = self
            .account_service()
            .preview_cash_replacement(
                &steps.ids(),
                &steps.withdrawal.account_id,
                &steps.deposit.account_id,
                figures_of(&steps, exchange_rate),
                steps.deposit.total_amount,
            )
            .await
            .map_err(TransferError::from)?;
        Ok(CashReplacement {
            steps,
            exchange_rate,
            preview,
        })
    }

    /// AGT-096 — replaces the two of `asked` with its cash transfer in one write, only while
    /// each stands as it was shown; `None` when not, nothing written. AGT-097 — with `mark`,
    /// the transfer's sides are an agent's.
    pub async fn replace_cash(
        &self,
        asked: &CashReplacement,
        mark: Option<&AgentRecording>,
    ) -> Result<Option<Vec<Transaction>>, TransferError> {
        let steps = &asked.steps;
        Ok(self
            .account_service()
            .replace_with_cash_transfer(
                &steps.shown(),
                &steps.withdrawal.account_id,
                &steps.deposit.account_id,
                figures_of(steps, asked.exchange_rate),
                steps.deposit.total_amount,
                mark.cloned(),
            )
            .await?)
    }

    /// AGT-094 — the rate the two imply, the deposit's amount over the withdrawal's: one
    /// within a currency, where the two amounts are the same; between two, within 10 % of the
    /// rate TRF-022 takes for the deposit's date, or any when there is none.
    async fn implied_rate(&self, steps: &TwoSteps) -> Result<i64, ReplacementError> {
        let (sent, received) = (steps.withdrawal.total_amount, steps.deposit.total_amount);
        let from = self.currency_of(&steps.withdrawal.account_id).await?;
        let to = self.currency_of(&steps.deposit.account_id).await?;
        // A withdrawal is recorded with a positive amount; one without implies no rate.
        if sent <= 0 {
            return Err(ReplacementError::NotATransfer(
                "the withdrawal moves no amount".to_string(),
            ));
        }
        if from == to {
            if sent != received {
                return Err(ReplacementError::NotATransfer(
                    "the withdrawal and the deposit amounts differ".to_string(),
                ));
            }
            return Ok(ONE);
        }
        let implied = i64::try_from(i128::from(received) * i128::from(ONE) / i128::from(sent))
            .map_err(|_| {
                ReplacementError::NotATransfer(
                    "the rate the two amounts imply is out of bounds".to_string(),
                )
            })?;
        let reference = self
            .transfer_rate(
                &steps.withdrawal.account_id,
                &steps.deposit.account_id,
                &steps.deposit.date,
            )
            .await?;
        if let Some(reference) = reference {
            let gap = (i128::from(implied) - i128::from(reference)).abs();
            if gap * 100 > i128::from(reference) * RATE_TOLERANCE_PERCENT {
                return Err(ReplacementError::NotATransfer(format!(
                    "the rate the two amounts imply is more than {RATE_TOLERANCE_PERCENT} % from the rate stored for {from} to {to} on the deposit's date"
                )));
            }
        }
        Ok(implied)
    }
}

/// AGT-095 — the figures of the cash transfer `steps` stand for: on the deposit's date, the
/// withdrawal's amount sent, at `exchange_rate`, with no note.
fn figures_of(steps: &TwoSteps, exchange_rate: i64) -> CashTransferFigures {
    CashTransferFigures {
        date: steps.deposit.date.clone(),
        amount: steps.withdrawal.total_amount,
        exchange_rate,
        note: None,
    }
}
