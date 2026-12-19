//! The tools wired over the application's services: the use cases an AI agent's calls run
//! through, built from the services the window uses.

use super::*;

impl AgentTools {
    /// Wires the tools over the application's services.
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
        transactions: Arc<dyn TransactionManager>,
        connections: Arc<AgentConnections>,
    ) -> Self {
        Self {
            creation: Arc::new(AccountCreationUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
                transactions,
            )),
            recorder: Arc::new(HoldingTransactionUseCase::new(
                Arc::clone(&account_service),
                Arc::clone(&asset_service),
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
            ),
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

    /// DEM-032 — the portfolio in use, read before each call.
    pub fn with_demo_switch(mut self, switch: Arc<PortfolioSwitch>) -> Self {
        self.demo = Some(switch);
        self
    }
}
