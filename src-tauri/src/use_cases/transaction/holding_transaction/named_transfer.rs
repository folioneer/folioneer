use super::named_recording::Change;
use super::orchestrator::HoldingTransactionUseCase;
use crate::context::account::{Account, WriteOffReason};
use crate::use_cases::transaction::shared::NamedTarget;
use crate::use_cases::transaction::shared::{refusal_from_lookup, Refusal};

/// AGT-055 — refuses a change given an argument its transaction does not take: `taken`, beyond
/// its date and its note.
pub fn ensure_taken(
    change: &Change,
    reason: Option<WriteOffReason>,
    taken: &[&str],
) -> Result<(), Refusal> {
    let c = &change.correction;
    let given = [
        ("quantity", c.quantity.is_some()),
        ("price", c.price.is_some()),
        ("total", c.total.is_some()),
        ("fees", c.fees.is_some()),
        ("rate", c.rate.is_some()),
        ("amount", change.amount.is_some()),
        ("new", change.new.is_some()),
        ("old", change.old.is_some()),
        ("reason", reason.is_some()),
    ];
    if given
        .iter()
        .any(|(name, is_given)| *is_given && !taken.contains(name))
    {
        return Err(Refusal {
            code: "InvalidArguments".to_string(),
            message: format!(
                "this transaction takes date, note, {} and nothing else",
                taken.join(", ")
            ),
        });
    }
    Ok(())
}

impl HoldingTransactionUseCase {
    /// AGT-065E — the sending and the receiving account a cash transfer names, each found as
    /// a recording finds its own (CLI-011), refused as it is.
    pub async fn find_accounts_by_name(
        &self,
        from: &str,
        to: &str,
    ) -> Result<(Account, Account), Refusal> {
        let sending = self
            .find_account_by_name(from)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let receiving = self
            .find_account_by_name(to)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        Ok((sending, receiving))
    }

    /// AGT-065A — the sending account, the receiving account and the asset a transfer names,
    /// each found as a recording finds its own (CLI-011), refused as it is.
    pub async fn find_transfer_by_name(
        &self,
        from: &str,
        to: &str,
        asset: &str,
    ) -> Result<(NamedTarget, NamedTarget), Refusal> {
        let sending = self
            .find_by_name(from, asset)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let receiving = self
            .find_account_by_name(to)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let receiving = NamedTarget {
            account_id: receiving.id,
            account_name: receiving.name,
            currency: receiving.currency,
            asset_id: sending.asset_id.clone(),
            asset_reference: sending.asset_reference.clone(),
        };
        Ok((sending, receiving))
    }
}
