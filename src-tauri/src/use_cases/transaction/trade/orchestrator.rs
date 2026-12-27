use crate::context::account::EntryDate;
use crate::context::account::{
    AccountError, AccountService, RecordingOp, RecordingPreview, TradeOp, Transaction,
};
use crate::context::asset::AssetServiceContract;
use crate::use_cases::transaction::shared::{
    ensure_account, ensure_cash_for, ensure_sellable, exchange_rate_for, told, Previewed,
};
use std::sync::Arc;

/// A purchase, a sale or a corrected dividend, checked as it is entered.
mod draft;
/// An opening balance: checked as it is entered, recorded, and previewed.
mod opening_balance;

pub use draft::{DraftKind, TransactionDraft, TransactionPreview};

/// What a purchase or a sale is recorded or previewed with (TRX-027, SEL-012), as a surface
/// sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeFigures {
    /// The asset traded.
    pub asset_id: String,
    /// The date.
    pub date: EntryDate,
    /// The quantity (micro-units).
    pub quantity: i64,
    /// The unit price (micro-units).
    pub unit_price: i64,
    /// The exchange rate given (micro-units); `None` takes the one the recording resolves
    /// (TRX-014).
    pub exchange_rate: Option<i64>,
    /// The fees (micro-units).
    pub fees: i64,
    /// A typed all-in total, which the unit price then follows.
    pub total_amount: Option<i64>,
    /// The note.
    pub note: Option<String>,
}

impl TradeFigures {
    /// What the account records, at the rate resolved.
    fn at(self, exchange_rate: i64) -> TradeOp {
        TradeOp {
            asset_id: self.asset_id,
            date: self.date,
            quantity: self.quantity,
            unit_price: self.unit_price,
            exchange_rate,
            fees: self.fees,
            total_amount: self.total_amount,
            note: self.note,
        }
    }
}
pub use opening_balance::{OpeningBalanceDraft, OpeningBalancePreview};

/// Records how a position is opened, grown and reduced: an opening balance, a purchase and a
/// sale.
///
/// `asset_service` gives the opening balance and the sale their archived-asset guards (TRX-050,
/// SEL-037) and seeds the system Cash Asset before a cash-affecting operation (CSH-010).
pub struct TradeUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl TradeUseCase {
    /// Creates a new TradeUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// AGT-072 — what recording a purchase would do, nothing written: `trade` at the rate the
    /// recording would take (TRX-014). The cash line it moves is not seeded: the account is not
    /// written.
    pub async fn preview_buy(
        &self,
        account_id: &str,
        trade: TradeFigures,
    ) -> Result<RecordingPreview, AccountError> {
        self.ensure_account(account_id).await?;
        let rate = self
            .exchange_rate_for(account_id, &trade.asset_id, trade.exchange_rate)
            .await?;
        self.account_service
            .preview_recording(account_id, RecordingOp::Buy(trade.at(rate)))
            .await
    }

    /// AGT-072 — what recording a sale would do, nothing written, with the sale's checks.
    pub async fn preview_sell(
        &self,
        account_id: &str,
        trade: TradeFigures,
    ) -> Result<RecordingPreview, AccountError> {
        self.ensure_sellable(account_id, &trade.asset_id).await?;
        self.ensure_account(account_id).await?;
        let rate = self
            .exchange_rate_for(account_id, &trade.asset_id, trade.exchange_rate)
            .await?;
        self.account_service
            .preview_recording(account_id, RecordingOp::Sell(trade.at(rate)))
            .await
    }

    /// Records a purchase of an asset into an account (TRX-027), at the rate given or the one
    /// the recording takes (TRX-014).
    /// Seeds the system Cash Asset for the account's currency (CSH-010) before delegating;
    /// the aggregate replays the cash holding inside `Account::buy_holding` (CSH-040 / CSH-041).
    pub async fn buy_holding(
        &self,
        account_id: &str,
        trade: TradeFigures,
    ) -> Result<Transaction, AccountError> {
        self.ensure_account(account_id).await?;
        let rate = self
            .exchange_rate_for(account_id, &trade.asset_id, trade.exchange_rate)
            .await?;
        self.ensure_cash_for(account_id, "buy_holding").await?;
        self.account_service
            .buy_holding(account_id, trade.at(rate))
            .await
    }

    /// Records a sale of an asset from an account (SEL-012, SEL-021, SEL-023, SEL-024), at the
    /// rate given or the one the recording takes (TRX-014).
    /// Seeds the system Cash Asset (CSH-010); the aggregate lazy-creates the Cash Holding
    /// when this is the first cash-affecting transaction (CSH-050 / CSH-012).
    pub async fn sell_holding(
        &self,
        account_id: &str,
        trade: TradeFigures,
    ) -> Result<Transaction, AccountError> {
        self.ensure_sellable(account_id, &trade.asset_id).await?;
        let rate = self
            .exchange_rate_for(account_id, &trade.asset_id, trade.exchange_rate)
            .await?;
        self.ensure_cash_for(account_id, "sell_holding").await?;
        self.account_service
            .sell_holding(account_id, trade.at(rate))
            .await
    }

    /// Neither the account nor the asset is archived (`shared::ensure_sellable`).
    async fn ensure_sellable(&self, account_id: &str, asset_id: &str) -> Result<(), AccountError> {
        ensure_sellable(
            &self.account_service,
            &*self.asset_service,
            account_id,
            asset_id,
        )
        .await
    }

    /// TRX-014 / TRX-015 — the rate a trade is recorded at, judged before what the account
    /// holds (`shared::exchange_rate_for`).
    async fn exchange_rate_for(
        &self,
        account_id: &str,
        asset_id: &str,
        given: Option<i64>,
    ) -> Result<i64, AccountError> {
        exchange_rate_for(
            &self.account_service,
            &*self.asset_service,
            account_id,
            asset_id,
            given,
        )
        .await
    }

    async fn ensure_account(&self, account_id: &str) -> Result<(), AccountError> {
        ensure_account(&self.account_service, account_id).await
    }

    /// The account is there and its cash line seeded (`shared::ensure_cash_for`).
    async fn ensure_cash_for(&self, account_id: &str, op: &str) -> Result<(), AccountError> {
        ensure_cash_for(&self.account_service, &*self.asset_service, account_id, op).await
    }

    /// AGT-072 — `previewed` as it is told: the account on the evening of `date`, without the
    /// recording and with it.
    pub(super) async fn told(
        &self,
        previewed: RecordingPreview,
        account_name: String,
        currency: String,
        date: EntryDate,
    ) -> Result<Previewed, AccountError> {
        told(
            &self.account_service,
            &*self.asset_service,
            previewed,
            account_name,
            currency,
            date.date(),
        )
        .await
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
