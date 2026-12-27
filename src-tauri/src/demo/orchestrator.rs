//! Opening and leaving the demo (DEM-010 to DEM-019A), and what the interface is told
//! (DEM-018).

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use specta::Type;

use crate::context::currency::{CurrencyService, DEFAULT_PORTFOLIO_COUNTRY};
use crate::core::logger::BACKEND;
use crate::core::{Database, Event, SideEffectEventBus};
use crate::shared::domain::iso_date::iso_text;

use super::dataset::{demo_date, Demo};
use super::error::DemoError;
use super::services::{record, DemoServices};
use super::switch::{OpenDemo, PortfolioSwitch};

/// The name each demo's folder starts with, under the system's temporary folder.
const FOLDER_PREFIX: &str = "folioneer-demo-";

/// DEM-018 — what the interface is told about the demo.
#[derive(Debug, Clone, Serialize, Type, PartialEq)]
pub(crate) struct DemoState {
    /// Whether a demo exists for the portfolio's country (DEM-011).
    pub available: bool,
    /// Whether the welcome offers one: the country's or, while none was chosen, the one of
    /// this computer's language (DEM-011A).
    pub welcome_available: bool,
    /// Whether the demo is open.
    pub open: bool,
    /// The demo's date, `YYYY-MM-DD` (DEM-017).
    pub date: String,
}

/// Opens and leaves the demo.
pub(crate) struct DemoPortfolio {
    switch: Arc<PortfolioSwitch>,
    /// Where a demo's database is made: the system's temporary folder.
    folder: PathBuf,
    /// Keeps the country chosen for the user's portfolio, read when asked (ACC-041A).
    settings: Arc<CurrencyService>,
    event_bus: Option<Arc<SideEffectEventBus>>,
}

impl DemoPortfolio {
    /// The demo, made under `folder`, offered for the country `settings` keeps.
    pub(crate) fn new(
        switch: Arc<PortfolioSwitch>,
        folder: PathBuf,
        settings: Arc<CurrencyService>,
    ) -> Self {
        Self {
            switch,
            folder,
            settings,
            event_bus: None,
        }
    }

    /// Tells the window when the demo opens or is left (DEM-018).
    pub(crate) fn with_event_bus(mut self, bus: Arc<SideEffectEventBus>) -> Self {
        self.event_bus = Some(bus);
        self
    }

    /// DEM-015 — the demos a previous run left behind, when it ended without leaving one (a
    /// crash, a kill), are removed: a launch starts on the user's portfolio. Called once at
    /// launch, before any demo opens.
    pub(crate) fn sweep_leftovers(&self) {
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return;
        };
        for entry in entries.flatten() {
            let leftover = entry
                .file_name()
                .to_string_lossy()
                .starts_with(FOLDER_PREFIX);
            if leftover && entry.path().is_dir() {
                if let Err(error) = std::fs::remove_dir_all(entry.path()) {
                    tracing::debug!(target: BACKEND, err = %error, "a demo left behind was not removed");
                }
            }
        }
    }

    /// DEM-011 — the demo of the portfolio's country, when one exists; DEM-011A — asked from the
    /// welcome while no country was chosen, the one of this computer's `welcome_language`. A
    /// country that cannot be read has none.
    async fn offered(&self, welcome_language: Option<&str>) -> Option<Demo> {
        match (
            self.settings.chosen_portfolio_country().await,
            welcome_language,
        ) {
            (Ok(Some(country)), _) => Demo::of_country(&country),
            (Ok(None), Some(language)) => Demo::of_language(language),
            (Ok(None), None) => Demo::of_country(DEFAULT_PORTFOLIO_COUNTRY),
            (Err(error), _) => {
                tracing::error!(target: BACKEND, err = ?error, "the portfolio's country could not be read: no demo is offered");
                None
            }
        }
    }

    /// DEM-018 — whether a demo is available, for the portfolio's country and for the welcome
    /// on a computer in `language` (a BCP 47 tag), whether it is open, and its date.
    pub(crate) async fn state(&self, language: &str) -> DemoState {
        DemoState {
            available: self.offered(None).await.is_some(),
            welcome_available: self.offered(Some(language)).await.is_some(),
            open: self.switch.is_open(),
            date: iso_text(demo_date()),
        }
    }

    /// DEM-010 to DEM-016 — makes the demo's database, read-only, and puts it in use.
    /// `welcome_language` is this computer's language when the welcome asks (DEM-011A).
    pub(crate) async fn open(&self, welcome_language: Option<&str>) -> Result<(), DemoError> {
        let Some(demo) = self.offered(welcome_language).await else {
            return Err(DemoError::NotAvailable);
        };
        if self.switch.is_open() {
            return Err(DemoError::AlreadyOpen);
        }
        let folder = self
            .folder
            .join(format!("{FOLDER_PREFIX}{}", uuid::Uuid::new_v4()));
        // The migrations' future cannot be proven `Send` across a command's await (a
        // compiler limit on sqlx's higher-ranked bounds): the demo is made on a blocking
        // thread of the same runtime.
        let runtime = tokio::runtime::Handle::current();
        let target = folder.clone();
        let made = tokio::task::spawn_blocking(move || runtime.block_on(made(demo, &target)))
            .await
            .unwrap_or_else(|error| Err(anyhow::anyhow!("the demo's task ended: {error}")));
        let opened = match made {
            Ok(db) => Arc::new(OpenDemo {
                date: demo_date(),
                services: DemoServices::over(db),
                folder: folder.clone(),
            }),
            Err(error) => {
                // DEM-019A — the user's portfolio stays open.
                tracing::error!(target: BACKEND, err = ?error, "the demo could not be made");
                let _ = std::fs::remove_dir_all(&folder);
                return Err(DemoError::Unreadable);
            }
        };
        if !self.switch.open(opened) {
            return Err(DemoError::AlreadyOpen);
        }
        tracing::info!(target: BACKEND, "the demo is open");
        self.publish(Event::DemoOpened);
        Ok(())
    }

    /// DEM-013 — puts the user's portfolio back in use.
    pub(crate) fn leave(&self) -> Result<(), DemoError> {
        if !self.switch.leave() {
            return Err(DemoError::NotOpen);
        }
        tracing::info!(target: BACKEND, "the demo is left");
        self.publish(Event::DemoLeft);
        Ok(())
    }

    fn publish(&self, event: Event) {
        if let Some(bus) = &self.event_bus {
            bus.publish(event);
        }
    }
}

/// DEM-010 — the demo's database, made in `folder` by this version's migrations, its
/// dataset recorded, then opened read-only (DEM-020).
async fn made(demo: Demo, folder: &std::path::Path) -> anyhow::Result<Arc<Database>> {
    std::fs::create_dir_all(folder)?;
    let writable = Database::new(folder.to_path_buf()).await?;
    record(demo, &writable).await?;
    writable.pool.close().await;
    Ok(Arc::new(Database::open_read_only(folder).await?))
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
