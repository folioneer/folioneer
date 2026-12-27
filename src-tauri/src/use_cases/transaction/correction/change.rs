//! What an agent changes of a transaction: the arguments its type takes, and what the
//! window's correction is given for them (AGT-050, AGT-087).

use super::owner_request::TypedTransaction;
use crate::context::account::EntryDate;
use crate::context::account::{CorrectionTerms, Transaction, TransactionType, WriteOffReason};
use crate::use_cases::shared::entered_today::kept_today;
use crate::use_cases::transaction::shared::{refusal_from_account, Refusal, SplitSize};
use jiff::civil::Date;

/// What an agent changes of a transaction it recorded (AGT-050): what is given replaces what
/// was recorded, the rest stays as it was.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Correction {
    /// The new date.
    pub date: Option<Date>,
    /// The new quantity, as decimal text (TRX-024B).
    pub quantity: Option<String>,
    /// The new unit price in the asset's currency (micro-units); never with `total`.
    pub price: Option<i64>,
    /// The new all-in total in the account's currency — for an opening balance, its total
    /// cost (micro-units); never with `price`.
    pub total: Option<i64>,
    /// The new fees (micro-units).
    pub fees: Option<i64>,
    /// The new exchange rate (micro-units).
    pub rate: Option<i64>,
    /// The new note.
    pub note: Option<String>,
}

/// What an agent asks to change of a transaction the owner typed (AGT-087): what is given
/// replaces what is stored, the rest stays. Which of these a transaction takes depends on its
/// type, as the window's correction of it does (TRX-031).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    /// What a purchase, a sale, an opening balance, free shares, a fee or interest changes,
    /// as `Correction` gives it: its date, quantity, price, total, fees, rate and note.
    pub correction: Correction,
    /// The amount of a deposit, a withdrawal, an Account Fee, a dividend or a return of
    /// capital (micro-units).
    pub amount: Option<i64>,
    /// The currency a dividend's or a return of capital's amount is in (DIV-040).
    pub currency: Option<String>,
    /// A split's shares after, for `old` before.
    pub new: Option<i64>,
    /// A split's shares before.
    pub old: Option<i64>,
}

/// The values the window's correction takes (TRX-031).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectionFields {
    /// The date.
    pub date: EntryDate,
    /// The quantity (micro-units): a split's factor, a deposit's or a dividend's amount, a
    /// return of capital's total received.
    pub quantity: i64,
    /// The unit price (micro-units).
    pub unit_price: i64,
    /// The currency said of what an asset pays; `None` keeps the recorded one (DIV-040).
    pub currency: Option<String>,
    /// The exchange rate given (micro-units); `None` keeps the recorded one (TRX-051).
    pub exchange_rate: Option<i64>,
    /// The fees (micro-units).
    pub fees: i64,
    /// A total kept as typed; `None` lets it follow the unit price.
    pub total: Option<i64>,
    /// The note.
    pub note: Option<String>,
}

impl CorrectionFields {
    /// What the account corrects the transaction with, at the rate resolved.
    pub(super) fn at(self, exchange_rate: i64) -> CorrectionTerms {
        CorrectionTerms {
            date: self.date,
            quantity: self.quantity,
            unit_price: self.unit_price,
            exchange_rate,
            fees: self.fees,
            total_amount: self.total,
            note: self.note,
        }
    }
}

/// A change of a transaction the owner typed, ready to be asked (AGT-087): the transaction
/// as it stands, as it would become, and what its correction takes.
#[derive(Debug, Clone)]
pub struct ChangeAsked {
    /// The transaction as it stands, with the names it is shown by.
    pub typed: TypedTransaction,
    /// The transaction as the correction would make it.
    pub becomes: Transaction,
    /// What the correction is given when the owner says yes.
    pub fields: CorrectionFields,
}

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
        ("currency", change.currency.is_some()),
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

/// AGT-087 — the arguments a type of transaction takes beyond its date and note, as the
/// window's correction of it does.
fn changes_taken(kind: TransactionType) -> &'static [&'static str] {
    match kind {
        TransactionType::Purchase | TransactionType::Sell => {
            &["quantity", "price", "total", "fees", "rate"]
        }
        // FRA-030 — a Fraction takes neither fees nor a rate.
        TransactionType::Fraction => &["quantity", "price", "total"],
        TransactionType::OpeningBalance => &["quantity", "total", "rate"],
        TransactionType::Deposit | TransactionType::Withdrawal | TransactionType::AccountFee => {
            &["amount"]
        }
        TransactionType::Dividend | TransactionType::ReturnOfCapital => {
            &["amount", "currency", "rate"]
        }
        TransactionType::Split => &["new", "old"],
        TransactionType::FreeShares
        | TransactionType::ManagementFee
        | TransactionType::Interest
        | TransactionType::WriteOff => &["quantity"],
        // TRF-031, SHX-031 — a part of a transfer or of a share exchange is corrected as the
        // operation it belongs to, never alone.
        TransactionType::TransferOut
        | TransactionType::TransferIn
        | TransactionType::ShareExchangeGiven
        | TransactionType::ShareExchangeReceived
        | TransactionType::ShareExchangeCash => &[],
    }
}

/// AGT-050 — the unit price and the total of a corrected purchase, sale, opening balance or
/// Fraction: a stored total is kept while nothing it is made of changes; a quantity, fees or a
/// rate that change without a new price or total make a purchase's or a sale's follow the unit
/// price. An opening balance's total cost and a Fraction's cash (FRA-030) change only by a new
/// total.
fn price_and_total(stored: &Transaction, correction: &Correction) -> (i64, Option<i64>) {
    let follows_the_price =
        (correction.quantity.is_some() || correction.fees.is_some() || correction.rate.is_some())
            && matches!(
                stored.transaction_type,
                TransactionType::Purchase | TransactionType::Sell
            );
    match (correction.price, correction.total) {
        (Some(price), _) => (price, None),
        (None, Some(total)) => (stored.unit_price, Some(total)),
        (None, None) if follows_the_price => (stored.unit_price, None),
        (None, None) => (stored.unit_price, Some(stored.total_amount)),
    }
}

/// AGT-050 / AGT-087 — what the window's correction is given for a change an agent asks of
/// `stored`: refused for an argument its type does not take (a write-off's reason taken only
/// when `takes_reason`), for both a price and a total and for one part of a split's ratio;
/// what is given replaces what is stored, the rest stays.
pub(super) fn change_fields(
    stored: &Transaction,
    change: &Change,
    reason: Option<WriteOffReason>,
    takes_reason: bool,
) -> Result<CorrectionFields, Refusal> {
    let kind = stored.transaction_type;
    let c = &change.correction;
    let mut taken = changes_taken(kind).to_vec();
    if takes_reason && kind == TransactionType::WriteOff {
        taken.push("reason");
    }
    ensure_taken(change, reason, &taken)?;
    if c.price.is_some() && c.total.is_some() {
        return Err(Refusal {
            code: "InvalidArguments".to_string(),
            message: "give either price or total, not both".to_string(),
        });
    }
    let quantity = match kind {
        TransactionType::Deposit
        | TransactionType::Withdrawal
        | TransactionType::AccountFee
        | TransactionType::Dividend
        | TransactionType::ReturnOfCapital => change.amount.unwrap_or(stored.quantity_figure()),
        TransactionType::Split => match (change.new, change.old) {
            (None, None) => stored.quantity_figure(),
            (Some(new), Some(old)) => SplitSize::Ratio {
                new: Some(new),
                old: Some(old),
            }
            .factor()
            .map_err(|error| refusal_from_account(&error))?,
            _ => {
                return Err(Refusal {
                    code: "InvalidArguments".to_string(),
                    message: "a split's ratio takes both new and old".to_string(),
                })
            }
        },
        _ => c
            .quantity
            .as_deref()
            .map(|text| {
                stored
                    .stored_correction_quantity(text)
                    .map_err(|error| refusal_from_account(&error.into()))
            })
            .transpose()?
            .unwrap_or(stored.quantity),
    };
    let (unit_price, total) = match kind {
        TransactionType::Purchase
        | TransactionType::Sell
        | TransactionType::Fraction
        | TransactionType::OpeningBalance => price_and_total(stored, c),
        _ => (stored.unit_price, None),
    };
    Ok(CorrectionFields {
        date: kept_today(c.date.unwrap_or(stored.date)),
        quantity,
        unit_price,
        currency: change.currency.clone(),
        exchange_rate: c.rate,
        fees: c.fees.unwrap_or(stored.fees),
        total,
        note: c.note.clone().or_else(|| stored.note.clone()),
    })
}
