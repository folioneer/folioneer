//! What the preview of an import shows: each row's status, what they count and need (IMP-030).

use super::already_recorded::RowJudgment;
use crate::context::account::{Account, AccountError, RecordingJudgment};
use crate::context::account_import::{
    AssetMatch, AssetRead, FileRead, OperationRead, RowFigures, RowRejection,
};
use crate::context::asset::{Asset, AssetClass};
use crate::shared::domain::{name::folded, quantity::from_surface};
use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

/// An exchange rate of one (micro-units): one currency in this version (IMP-037).
pub(super) const SAME_CURRENCY: i64 = 1_000_000;

/// Why a row is rejected (IMP-030).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "code")]
pub enum RowReason {
    /// It does not read through the mapper in use (IMP-016, IMP-022, IMP-030, IMP-031,
    /// IMP-034).
    Unread {
        /// What does not read.
        rejection: RowRejection,
    },
    /// Its asset's currency, or its own, is not the account's (IMP-037).
    OtherCurrency,
    /// A dividend of an asset the account does not hold (DIV-011).
    AssetNotHeld,
    /// Manual entry refuses it, with the reason it gives (IMP-035).
    ManualEntry {
        /// The refusal manual entry gives.
        refusal: AccountError,
    },
}

/// A row's status in the preview (IMP-030).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "status")]
pub enum RowStatus {
    /// Recorded on confirmation (IMP-050); `funding` is the deposit a purchase the cash cannot
    /// fund needs (IMP-038).
    Ready {
        /// The operation read.
        operation: OperationRead,
        /// The asset matched; `None` for a row of cash.
        asset_id: Option<String>,
        /// The deposit the purchase needs, in the account's currency (micro-units).
        funding: Option<i64>,
    },
    /// Not recorded, with its reason.
    Rejected {
        /// Why.
        reason: RowReason,
        /// The operation read; none for a row that did not read as one.
        operation: Option<OperationRead>,
    },
    /// No asset of the portfolio matches it (IMP-032).
    UnknownAsset {
        /// The asset as read.
        asset: AssetRead,
        /// The operation read.
        operation: OperationRead,
    },
    /// The account holds it already (IMP-036).
    AlreadyRecorded {
        /// The operation read.
        operation: OperationRead,
        /// The asset matched; `None` for a row of cash.
        asset_id: Option<String>,
        /// The date of the cash transfer it is a side of, when it is not the row's (IMP-036B).
        #[specta(type = Option<String>)]
        transfer_date: Option<Date>,
    },
    /// A label the mapper leaves to record by hand (IMP-022).
    NotImported {
        /// The label read.
        label: String,
        /// The date, when it reads.
        date: Option<String>,
        /// The asset as read.
        asset: AssetRead,
    },
    /// A trade tax added to the purchase on line `purchase_line`, of that purchase's status
    /// (IMP-034).
    JoinedTradeTax {
        /// The purchase's line number.
        purchase_line: u32,
        /// The trade tax as read.
        operation: OperationRead,
    },
}

/// A row of the file in the preview.
#[derive(Debug, Clone, Serialize, Type)]
pub struct PreviewRow {
    /// Its line number in the file, from 1 for the header.
    pub line: u32,
    /// Its status.
    pub status: RowStatus,
    /// IMP-030 — its total as manual entry computes it (TRX-026, SEL-023), or the amount it
    /// reads (micro-units); none for a row without figures.
    pub amount: Option<i64>,
}

/// How many rows hold each status; a joined trade tax counts with its purchase (IMP-030).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
pub struct PreviewCounts {
    /// Ready rows.
    pub ready: u32,
    /// Rejected rows.
    pub rejected: u32,
    /// Rows of an unknown asset.
    pub unknown_asset: u32,
    /// Rows already recorded.
    pub already_recorded: u32,
    /// Rows not imported.
    pub not_imported: u32,
}

/// IMP-068 — the deposits the ready purchases need, and what is left to record without them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
pub struct DepositsNeeded {
    /// How many purchases need one.
    pub count: u32,
    /// Their total (micro-units).
    pub total: i64,
    /// The ready rows left when the deposits are left out (IMP-051B).
    pub ready_without: u32,
}

/// IMP-067 — the rows of one unknown asset: those whose first text read is the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct UnknownAssetRows {
    /// The first the rows read of their ISIN, reference and name: what a match stands for.
    pub read: String,
    /// The asset as the first row read it.
    pub asset: AssetRead,
    /// Its rows' line numbers.
    pub lines: Vec<u32>,
}

/// IMP-067 — an asset a row can be matched to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct MatchableAsset {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// IMP-030 — a file read through a mapper, each row judged; nothing written (IMP-017).
#[derive(Debug, Clone, Serialize, Type)]
pub struct ImportPreview {
    /// How the file was read.
    pub file: FileRead,
    /// Every row that is not blank, in the file's order.
    pub rows: Vec<PreviewRow>,
    /// How many rows hold each status.
    pub counts: PreviewCounts,
    /// IMP-053, IMP-066 — the file holds rows, and every one is already recorded.
    pub all_recorded: bool,
    /// The deposits the ready purchases need (IMP-038).
    pub deposits: DepositsNeeded,
    /// The unknown assets, each with its rows, as first met (IMP-067).
    pub unknown_assets: Vec<UnknownAssetRows>,
    /// What an unknown asset can be matched to, by name: archived ones included, no Cash
    /// Asset (IMP-032, IMP-067).
    pub matchable_assets: Vec<MatchableAsset>,
}

/// The status a judgment gives a row (IMP-035, IMP-036, IMP-038).
pub(super) fn status_of(
    operation: OperationRead,
    asset_id: Option<String>,
    judgment: RowJudgment,
) -> RowStatus {
    let judged = match judgment {
        RowJudgment::AlreadyRecorded { transfer_date } => {
            return RowStatus::AlreadyRecorded {
                operation,
                asset_id,
                transfer_date,
            }
        }
        RowJudgment::Judged(judged) => judged,
    };
    match judged {
        RecordingJudgment::Ready { funding } => RowStatus::Ready {
            operation,
            asset_id,
            funding,
        },
        RecordingJudgment::NotHeld => RowStatus::Rejected {
            reason: RowReason::AssetNotHeld,
            operation: Some(operation),
        },
        RecordingJudgment::Refused(refusal) => RowStatus::Rejected {
            reason: RowReason::ManualEntry { refusal },
            operation: Some(operation),
        },
    }
}

/// IMP-068 — how many ready purchases need a deposit, how much, and what is left without them.
pub(super) fn deposits_needed(rows: &[PreviewRow], ready: u32) -> DepositsNeeded {
    let (count, total) = rows
        .iter()
        .fold((0_u32, 0_i64), |(count, total), row| match row.status {
            RowStatus::Ready {
                funding: Some(funding),
                ..
            } => (count.saturating_add(1), total.saturating_add(funding)),
            _ => (count, total),
        });
    DepositsNeeded {
        count,
        total,
        ready_without: ready.saturating_sub(count),
    }
}

/// IMP-067 — each unknown asset once, with its rows; a row reading nothing has no group.
pub(super) fn unknown_assets(rows: &[PreviewRow]) -> Vec<UnknownAssetRows> {
    let mut groups: Vec<UnknownAssetRows> = Vec::new();
    for row in rows {
        let RowStatus::UnknownAsset { asset, .. } = &row.status else {
            continue;
        };
        let Some(read) = asset
            .isin
            .as_ref()
            .or(asset.reference.as_ref())
            .or(asset.name.as_ref())
        else {
            continue;
        };
        let key = folded(read);
        match groups.iter_mut().find(|group| folded(&group.read) == key) {
            Some(group) => group.lines.push(row.line),
            None => groups.push(UnknownAssetRows {
                read: read.clone(),
                asset: asset.clone(),
                lines: vec![row.line],
            }),
        }
    }
    groups
}

/// IMP-032 / IMP-033 / IMP-033A — the asset a row names: the mapper's matches first, then its ISIN,
/// its reference and its name, the first matching exactly one asset.
pub(super) fn matched<'a>(
    read: &AssetRead,
    matches: &[AssetMatch],
    assets: &'a [Asset],
) -> Option<&'a Asset> {
    let by_code = |code: &str| code.trim().to_lowercase();
    // A match is compared as the field it was read from is (IMP-033).
    let fields = [
        read.isin.as_deref().map(by_code),
        read.reference.as_deref().map(by_code),
    ];
    let name = read.name.as_deref().map(folded);
    let remembered = matches
        .iter()
        .filter(|matched| {
            fields.contains(&Some(by_code(&matched.read)))
                || name.as_ref() == Some(&folded(&matched.read))
        })
        .find_map(|matched| assets.iter().find(|asset| asset.id == matched.asset_id));
    if remembered.is_some() {
        return remembered;
    }
    let unique = |is: &dyn Fn(&Asset) -> bool| {
        let mut found = assets.iter().filter(|asset| is(asset));
        match (found.next(), found.next()) {
            (Some(asset), None) => Some(asset),
            _ => None,
        }
    };
    let by_isin = |isin: &String| {
        unique(&|asset: &Asset| {
            asset
                .isin
                .as_deref()
                .is_some_and(|own| by_code(own) == by_code(isin))
        })
    };
    let by_reference = |reference: &String| {
        unique(&|asset: &Asset| by_code(&asset.reference) == by_code(reference))
    };
    let by_name = |name: &String| unique(&|asset: &Asset| folded(&asset.name) == folded(name));
    read.isin
        .as_ref()
        .and_then(by_isin)
        .or_else(|| read.reference.as_ref().and_then(by_reference))
        .or_else(|| read.name.as_ref().and_then(by_name))
}

/// IMP-032, IMP-067 — every asset of the portfolio but the Cash Assets, by name.
pub(super) fn matchable(assets: &[Asset]) -> Vec<MatchableAsset> {
    let mut held: Vec<MatchableAsset> = assets
        .iter()
        .filter(|asset| asset.class != AssetClass::Cash)
        .map(|asset| MatchableAsset {
            id: asset.id.clone(),
            name: asset.name.clone(),
        })
        .collect();
    held.sort_by_key(|asset| folded(&asset.name));
    held
}

/// IMP-030 — what a row's amount column shows; manual entry's own totals for a trade.
pub(super) fn amount_of(status: &RowStatus) -> Option<i64> {
    let operation = match status {
        RowStatus::Ready { operation, .. }
        | RowStatus::AlreadyRecorded { operation, .. }
        | RowStatus::UnknownAsset { operation, .. }
        | RowStatus::JoinedTradeTax { operation, .. } => operation,
        RowStatus::Rejected { operation, .. } => operation.as_ref()?,
        RowStatus::NotImported { .. } => return None,
    };
    Some(match operation.figures {
        RowFigures::Purchase {
            quantity,
            unit_price,
            fees,
        } => {
            Account::compute_purchase_total(from_surface(quantity), unit_price, SAME_CURRENCY, fees)
        }
        RowFigures::Sale {
            quantity,
            unit_price,
            fees,
        } => Account::compute_sell_total(from_surface(quantity), unit_price, SAME_CURRENCY, fees),
        RowFigures::Dividend { amount }
        | RowFigures::Deposit { amount }
        | RowFigures::Withdrawal { amount }
        | RowFigures::AccountFee { amount }
        | RowFigures::TradeTax { amount, .. } => amount,
    })
}

/// IMP-030 — the rows of each status; a joined trade tax counts with its purchase.
pub(super) fn count(rows: &[PreviewRow]) -> PreviewCounts {
    rows.iter()
        .fold(PreviewCounts::default(), |mut counts, row| {
            match row.status {
                RowStatus::Ready { .. } => counts.ready += 1,
                RowStatus::Rejected { .. } => counts.rejected += 1,
                RowStatus::UnknownAsset { .. } => counts.unknown_asset += 1,
                RowStatus::AlreadyRecorded { .. } => counts.already_recorded += 1,
                RowStatus::NotImported { .. } => counts.not_imported += 1,
                RowStatus::JoinedTradeTax { .. } => {}
            }
            counts
        })
}
