use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

use super::transaction::{Transaction, TransactionType};
use super::{EntryDate, TransferEnd};
use crate::shared::domain::quantity::quantity_text;

/// What a transfer is placed from (TRF-020 to TRF-022), its rate resolved: what recording,
/// previewing and correcting one are given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferTerms {
    /// The day of the transfer.
    pub date: EntryDate,
    /// The quantity leaving the sending account (hundred-millionths).
    pub quantity_sent: i64,
    /// The quantity reaching the receiving account (hundred-millionths).
    pub quantity_received: i64,
    /// The rate from the sending account's currency to the receiving one's (micro-units);
    /// one between accounts of one currency.
    pub exchange_rate: i64,
    /// The note every part carries.
    pub note: Option<String>,
}

/// A transfer read as one from its parts (TRF-060): it is not stored on its own. A cash
/// transfer is read the same way (TRF-077): its asset is the sending account's Cash Asset,
/// its quantities the cash sent and the cash received, its cost the amount sent.
#[derive(Debug, Clone, PartialEq, Eq, Type)]
pub struct TransferView {
    /// Identifies the operation.
    pub transfer_id: String,
    /// The sending account: the transfer out's.
    pub from_account_id: String,
    /// The receiving account: the transfer in's.
    pub to_account_id: String,
    /// The asset moved.
    pub asset_id: String,
    /// The day of the transfer: the transfer in's (TRF-060).
    #[specta(type = String)]
    pub date: Date,
    /// What left the sending account: the transfer out's quantity plus its fee in kind's
    /// (TRX-024); given as decimal text at the asset's scale (TRX-024B).
    #[specta(type = String)]
    pub quantity_sent: i64,
    /// What reached the receiving account: the transfer in's quantity (TRX-024); given as
    /// decimal text at the asset's scale (TRX-024B).
    #[specta(type = String)]
    pub quantity_received: i64,
    /// The cost the transfer out moved, in the sending account's currency (micro-units).
    pub cost: i64,
    /// The rate used between the two accounts' currencies: the transfer in's (micros).
    pub exchange_rate: i64,
    /// The transfer in's note.
    pub note: Option<String>,
}

// TRX-024B — the quantities are given as decimal text at the scale of the transfer's asset:
// a cash transfer's at the cash line's, which no field-level serializer can tell.
impl Serialize for TransferView {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let quantity = |quantity: i64| quantity_text(&self.asset_id, quantity);
        let mut view = serializer.serialize_struct("TransferView", 10)?;
        view.serialize_field("transfer_id", &self.transfer_id)?;
        view.serialize_field("from_account_id", &self.from_account_id)?;
        view.serialize_field("to_account_id", &self.to_account_id)?;
        view.serialize_field("asset_id", &self.asset_id)?;
        view.serialize_field("date", &self.date)?;
        view.serialize_field("quantity_sent", &quantity(self.quantity_sent))?;
        view.serialize_field("quantity_received", &quantity(self.quantity_received))?;
        view.serialize_field("cost", &self.cost)?;
        view.serialize_field("exchange_rate", &self.exchange_rate)?;
        view.serialize_field("note", &self.note)?;
        view.end()
    }
}

/// ACC-019B — a transfer with another account, to delete before the account is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct TransferToDelete {
    /// Identifies the operation.
    pub transfer_id: String,
    /// The day of the transfer.
    #[specta(type = String)]
    pub date: Date,
    /// The asset moved: the Cash Asset for cash.
    pub asset_id: String,
    /// The end the account to delete is at.
    pub end: TransferEnd,
    /// The account to delete is archived: the transfer waits for it to be unarchived (ACC-061A).
    pub account_archived: bool,
    /// The other account.
    pub other_account_id: String,
    /// Its name.
    pub other_account_name: String,
    /// The other account is archived, which the transfer waits for too.
    pub other_account_archived: bool,
}

impl TransferView {
    /// TRF-060 — the transfer `transfer_id` read from its parts, in every account holding
    /// one; none when it has lost a side (TRF-041).
    pub fn from_parts(transfer_id: &str, parts: &[Transaction]) -> Option<Self> {
        let of = |kind: TransactionType| {
            parts.iter().find(|part| {
                part.transaction_type == kind && part.transfer_id.as_deref() == Some(transfer_id)
            })
        };
        let sent = of(TransactionType::TransferOut)?;
        let received = of(TransactionType::TransferIn)?;
        let fee = of(TransactionType::WriteOff).map_or(0, |fee| fee.quantity);
        Some(Self {
            transfer_id: transfer_id.to_string(),
            from_account_id: sent.account_id.clone(),
            to_account_id: received.account_id.clone(),
            asset_id: sent.asset_id.clone(),
            date: received.date,
            quantity_sent: sent.quantity.saturating_add(fee),
            quantity_received: received.quantity,
            cost: sent.total_amount,
            exchange_rate: received.exchange_rate,
            note: received.note.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::iso_date::day;
    use serde_json::json;

    fn view(asset_id: &str, sent: i64, received: i64) -> TransferView {
        TransferView {
            transfer_id: "transfer-1".to_string(),
            from_account_id: "from".to_string(),
            to_account_id: "to".to_string(),
            asset_id: asset_id.to_string(),
            date: day("2024-03-01"),
            quantity_sent: sent,
            quantity_received: received,
            cost: 300_000_000,
            exchange_rate: 1_100_000,
            note: None,
        }
    }

    // TRF-060 / TRX-024B — a transfer of an asset gives its quantities at the scale of a
    // non-cash asset, and every field under its name.
    #[test]
    fn trf_060_a_transfer_gives_its_quantities_as_text() {
        let read =
            serde_json::to_value(view("asset-1", 250_000_000, 200_000_000)).expect("serialized");

        assert_eq!(
            read,
            json!({
                "transfer_id": "transfer-1",
                "from_account_id": "from",
                "to_account_id": "to",
                "asset_id": "asset-1",
                "date": "2024-03-01",
                "quantity_sent": "2.5",
                "quantity_received": "2",
                "cost": 300_000_000,
                "exchange_rate": 1_100_000,
                "note": null,
            })
        );
    }

    // TRF-077 / TRX-024B — a cash transfer gives the cash sent and received at the cash
    // line's scale.
    #[test]
    fn trf_077_a_cash_transfer_gives_its_cash_at_the_cash_scale() {
        let read = serde_json::to_value(view("system-cash-eur", 300_000_000, 330_500_000))
            .expect("serialized");

        assert_eq!(read["quantity_sent"], json!("300"));
        assert_eq!(read["quantity_received"], json!("330.5"));
    }
}
