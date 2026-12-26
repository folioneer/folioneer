// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use super::error::ShareExchangeError;
use super::orchestrator::{ShareExchangeCorrection, ShareExchangeRequest, ShareExchangeUseCase};
use crate::context::account::{AccountError, ShareExchangeView, TransactionView};
use crate::demo::PortfolioSwitch;
use crate::shared::domain::quantity::stored_non_cash_quantity;
use crate::use_cases::shared::entered_today::entered_today;
use crate::use_cases::transaction::shared::fraction_part::FractionPartDTO;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Arc;
use tauri::State;

/// Parameters for recording or previewing a share exchange (SHX-010, SHX-011).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ShareExchangeDTO {
    /// The account holding the asset given up.
    pub account_id: String,
    /// The asset given up.
    pub asset_given_id: String,
    /// The asset received — another one (SHX-010).
    pub asset_received_id: String,
    /// Business date (YYYY-MM-DD).
    pub date: String,
    /// Quantity given up (decimal text, strictly positive, TRX-024B).
    pub quantity_given: String,
    /// Quantity received (decimal text, strictly positive, TRX-024B).
    pub quantity_received: String,
    /// Cash paid with the exchange, in the given asset's currency (micros); `null` without.
    pub cash_paid: Option<i64>,
    /// Rate of the cash paid to the account's currency (micros); `null` takes one between the
    /// same currencies.
    pub cash_rate: Option<i64>,
    /// Value of one share received, in the received asset's currency (micros); `null` takes
    /// the price recorded on the date (SHX-011A).
    pub value_received: Option<i64>,
    /// Rate of that value to the account's currency (micros); `null` takes one between the
    /// same currencies, else the stored rate of the date (SHX-011).
    pub value_rate: Option<i64>,
    /// Optional note, carried by every part.
    pub note: Option<String>,
    /// SHX-010B — a spin-off: the original kept, `quantity_given` none or 0, else refused.
    pub spin_off: bool,
    /// SHX-010B — a spin-off's percentage of the original's cost (millionths of a percent);
    /// `null` moves nothing.
    pub spin_off_percentage: Option<i64>,
    /// FRA-024 — the fraction of the shares received sold for cash, recorded with the
    /// exchange; `quantity_received` is then what was delivered (FRA-024A). `null` without.
    pub fraction: Option<FractionPartDTO>,
}

/// Parameters for correcting a share exchange (SHX-030); its account and assets are fixed.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CorrectShareExchangeDTO {
    /// The share exchange corrected.
    pub share_exchange_id: String,
    /// Corrected business date (YYYY-MM-DD).
    pub date: String,
    /// Corrected quantity given up (decimal text).
    pub quantity_given: String,
    /// Corrected quantity received (decimal text).
    pub quantity_received: String,
    /// Corrected cash paid (micros); `null` takes the cash part away.
    pub cash_paid: Option<i64>,
    /// Corrected rate of the cash paid (micros).
    pub cash_rate: Option<i64>,
    /// Corrected value of one share received (micros); `null` takes the price of the date.
    pub value_received: Option<i64>,
    /// Corrected rate of that value (micros).
    pub value_rate: Option<i64>,
    /// Corrected note.
    pub note: Option<String>,
    /// SHX-030B — whether the exchange corrected is a spin-off; it cannot change.
    pub spin_off: bool,
    /// SHX-030A — a spin-off's corrected percentage (millionths of a percent); `null` removes it.
    pub spin_off_percentage: Option<i64>,
}

/// TRX-024B — a quantity the window sent as decimal text, as stored.
fn read_quantity(text: &str) -> Result<i64, ShareExchangeError> {
    stored_non_cash_quantity(text).map_err(|error| AccountError::from(error).into())
}

/// SHX-010B — a spin-off gives up no quantity: none sent reads as 0, and anything else is
/// read for the core to refuse.
fn given_quantity(spin_off: bool, text: &str) -> Result<i64, ShareExchangeError> {
    if spin_off && text.trim().is_empty() {
        Ok(0)
    } else {
        read_quantity(text)
    }
}

fn request_of(dto: ShareExchangeDTO) -> Result<(String, ShareExchangeRequest), ShareExchangeError> {
    let fraction = dto
        .fraction
        .as_ref()
        .map(|fraction| fraction.read(&dto.asset_received_id))
        .transpose()?;
    let request = ShareExchangeRequest {
        asset_given_id: dto.asset_given_id,
        asset_received_id: dto.asset_received_id,
        date: entered_today(&dto.date)?,
        quantity_given: given_quantity(dto.spin_off, &dto.quantity_given)?,
        quantity_received: read_quantity(&dto.quantity_received)?,
        cash_paid: dto.cash_paid,
        cash_rate: dto.cash_rate,
        value_received: dto.value_received,
        value_rate: dto.value_rate,
        note: dto.note,
        spin_off: dto.spin_off,
        spin_off_percentage: dto.spin_off_percentage,
        fraction,
    };
    Ok((dto.account_id, request))
}

async fn record(
    uc: &ShareExchangeUseCase,
    dto: ShareExchangeDTO,
) -> Result<Vec<TransactionView>, ShareExchangeError> {
    let (account_id, request) = request_of(dto)?;
    uc.record_share_exchange(&account_id, request)
        .await
        .map(|parts| parts.iter().map(TransactionView::from).collect())
}

async fn preview(
    uc: &ShareExchangeUseCase,
    dto: ShareExchangeDTO,
) -> Result<ShareExchangeView, ShareExchangeError> {
    let (account_id, request) = request_of(dto)?;
    uc.preview_share_exchange_view(&account_id, request).await
}

async fn correct(
    uc: &ShareExchangeUseCase,
    dto: CorrectShareExchangeDTO,
) -> Result<Vec<TransactionView>, ShareExchangeError> {
    let correction = ShareExchangeCorrection {
        date: entered_today(&dto.date)?,
        quantity_given: given_quantity(dto.spin_off, &dto.quantity_given)?,
        quantity_received: read_quantity(&dto.quantity_received)?,
        cash_paid: dto.cash_paid,
        cash_rate: dto.cash_rate,
        value_received: dto.value_received,
        value_rate: dto.value_rate,
        note: dto.note,
        spin_off: dto.spin_off,
        spin_off_percentage: dto.spin_off_percentage,
    };
    uc.correct_share_exchange(&dto.share_exchange_id, correction)
        .await
        .map(|parts| parts.iter().map(TransactionView::from).collect())
}

/// Records a share exchange as one operation (SHX-010 to SHX-029); returns its parts.
#[tauri::command]
#[specta::specta]
pub async fn record_share_exchange(
    uc: State<'_, ShareExchangeUseCase>,
    dto: ShareExchangeDTO,
) -> Result<Vec<TransactionView>, ShareExchangeError> {
    record(&uc, dto).await
}

/// A share exchange read as one as recording it would make it, nothing written (SHX-052).
#[tauri::command]
#[specta::specta]
pub async fn preview_share_exchange(
    uc: State<'_, ShareExchangeUseCase>,
    dto: ShareExchangeDTO,
) -> Result<ShareExchangeView, ShareExchangeError> {
    preview(&uc, dto).await
}

/// Corrects a share exchange as one operation (SHX-030); returns its parts.
#[tauri::command]
#[specta::specta]
pub async fn correct_share_exchange(
    uc: State<'_, ShareExchangeUseCase>,
    dto: CorrectShareExchangeDTO,
) -> Result<Vec<TransactionView>, ShareExchangeError> {
    correct(&uc, dto).await
}

/// A share exchange read as one from its parts (SHX-050).
#[tauri::command]
#[specta::specta]
pub async fn get_share_exchange(
    uc: State<'_, ShareExchangeUseCase>,
    switch: State<'_, Arc<PortfolioSwitch>>,
    share_exchange_id: String,
) -> Result<ShareExchangeView, ShareExchangeError> {
    crate::in_portfolio!(switch, uc, share_exchange, |uc| {
        uc.get_share_exchange(&share_exchange_id).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::account::{
        AccountService, SqliteAccountRepository, SqliteHoldingRepository,
        SqliteTransactionRepository,
    };
    use crate::context::asset::{
        AssetService, SqliteAssetCategoryRepository, SqliteAssetPriceRepository,
        SqliteAssetRepository,
    };
    use crate::context::currency::{
        CurrencyService, SqliteCurrencyPairRepository, SqliteCurrencyRateRepository,
    };
    use crate::use_cases::transaction::share_exchange::ShareExchangeTask;
    use std::sync::Arc;

    /// The use case over an empty portfolio in memory.
    async fn use_case() -> ShareExchangeUseCase {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        ShareExchangeUseCase::new(
            Arc::new(AccountService::new(
                Box::new(SqliteAccountRepository::new(pool.clone())),
                Box::new(SqliteHoldingRepository::new(pool.clone())),
                Box::new(SqliteTransactionRepository::new(pool.clone())),
            )),
            Arc::new(AssetService::new(
                Box::new(SqliteAssetRepository::new(pool.clone())),
                Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
                Box::new(SqliteAssetPriceRepository::new(pool.clone())),
            )),
            Arc::new(CurrencyService::new(
                Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
                Box::new(SqliteCurrencyRateRepository::new(pool)),
            )),
        )
    }

    fn dto(quantity_given: &str) -> ShareExchangeDTO {
        ShareExchangeDTO {
            account_id: "acc".into(),
            asset_given_id: "a".into(),
            asset_received_id: "b".into(),
            date: "2024-06-01".into(),
            quantity_given: quantity_given.into(),
            quantity_received: "4".into(),
            cash_paid: None,
            cash_rate: None,
            value_received: None,
            value_rate: None,
            note: None,
            spin_off: false,
            spin_off_percentage: None,
            fraction: None,
        }
    }

    // TRX-024B / TRX-024G — a quantity the window sends that is no figure is refused before
    // the core is asked, by the recording and its preview alike.
    #[tokio::test]
    async fn trx_024g_a_quantity_text_that_is_no_figure_is_refused() {
        let uc = use_case().await;
        for result in [
            record(&uc, dto("ten")).await.map(|_| ()),
            preview(&uc, dto("ten")).await.map(|_| ()),
        ] {
            assert!(
                matches!(
                    result,
                    Err(ShareExchangeError::Account(
                        AccountError::QuantityNotPositive
                    ))
                ),
                "{result:?}"
            );
        }
    }

    // SHX-010 — a quantity read, the recording and the preview reach the core, which checks the
    // assets: an unknown one is refused.
    #[tokio::test]
    async fn shx_010_the_commands_reach_the_core() {
        let uc = use_case().await;
        for result in [
            record(&uc, dto("10")).await.map(|_| ()),
            preview(&uc, dto("10")).await.map(|_| ()),
        ] {
            assert!(
                matches!(
                    result,
                    Err(ShareExchangeError::UseCase(
                        ShareExchangeTask::AssetNotFound
                    ))
                ),
                "{result:?}"
            );
        }
    }

    // SHX-030 / SHX-050 — an unknown exchange is refused by the correction, its quantities read.
    #[tokio::test]
    async fn shx_030_an_unknown_exchange_is_not_corrected() {
        let uc = use_case().await;
        let correction = |given: &str| CorrectShareExchangeDTO {
            share_exchange_id: "none".into(),
            date: "2024-06-01".into(),
            quantity_given: given.into(),
            quantity_received: "4".into(),
            cash_paid: None,
            cash_rate: None,
            value_received: None,
            value_rate: None,
            note: None,
            spin_off: false,
            spin_off_percentage: None,
        };
        assert!(matches!(
            correct(&uc, correction("ten")).await,
            Err(ShareExchangeError::Account(
                AccountError::QuantityNotPositive
            ))
        ));
        assert!(matches!(
            correct(&uc, correction("10")).await,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeNotFound
            ))
        ));
    }
}
