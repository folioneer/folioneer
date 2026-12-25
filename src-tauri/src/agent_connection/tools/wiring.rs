//! The tools wired over the application's services: the use cases an AI agent's calls run
//! through, built from the services the window uses.

use super::*;
use crate::context::account::{HoldingNoteService, SplitMarkService};
use crate::context::fee_schedule::FeeScheduleService;
use crate::use_cases::shared::by_name::PortfolioNames;

impl AgentTools {
    /// Wires the tools over the application's services.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
        transactions: Arc<dyn TransactionManager>,
        fee_schedules: Arc<FeeScheduleService>,
        holding_notes: Arc<HoldingNoteService>,
        connections: Arc<AgentConnections>,
    ) -> Self {
        Self {
            creation: Arc::new(AccountCreationUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
                transactions,
            )),
            correction: Arc::new(CorrectionUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            listing: Arc::new(ListingUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            prices: Arc::new(NamedPriceUseCase::new(Arc::clone(&asset_service))),
            fraction: Arc::new(FractionUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            split: Arc::new(SplitUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            trade: Arc::new(TradeUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            by_name: Arc::new(ByName::new(Arc::new(PortfolioNames {
                accounts: Arc::clone(&account_service),
                assets: Arc::clone(&asset_service),
            }))),
            cash: Arc::new(CashUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            income: Arc::new(IncomeUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            return_of_capital: Arc::new(ReturnOfCapitalUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            write_off: Arc::new(WriteOffUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            account_fee: Arc::new(AccountFeeUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
            )),
            management_fee: Arc::new(ManagementFeeUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
                Arc::clone(&fee_schedules),
            )),
            transfer: Arc::new(TransferUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
                Arc::clone(&currency_service),
            )),
            share_exchange: Arc::new(ShareExchangeUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
                Arc::clone(&currency_service),
            )),
            summaries: AccountSummaryUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
                Arc::clone(&currency_service),
            ),
            details: AccountDetailsUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
                Arc::clone(&currency_service),
            )
            .with_fee_schedules(fee_schedules)
            // HNO-040 — the holdings an AI agent reads carry their notes, as the window's do.
            .with_holding_notes(holding_notes),
            performance: GlobalPerformanceUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
                Arc::clone(&currency_service),
            ),
            currency_service,
            account_service,
            asset_service,
            connections,
            demo: None,
        }
    }

    /// MKT-235 — the holdings an AI agent reads set the splits that carry a split mark aside,
    /// as the window's do.
    pub fn with_split_marks(mut self, split_marks: Arc<SplitMarkService>) -> Self {
        self.details = self.details.with_split_marks(split_marks);
        self
    }

    /// DEM-032 — the portfolio in use, read before each call.
    pub fn with_demo_switch(mut self, switch: Arc<PortfolioSwitch>) -> Self {
        self.demo = Some(switch);
        self
    }
}
