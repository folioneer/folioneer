//! Opening and leaving the demo (DEM-010 to DEM-019A), and what the interface is told
//! (DEM-018).

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use specta::Type;

use crate::context::account::PortfolioCountrySource;
use crate::core::logger::BACKEND;
use crate::core::{Database, Event, SideEffectEventBus};

use super::dataset::{demo_date, COUNTRY};
use super::error::DemoError;
use super::services::{record, DemoServices};
use super::switch::{OpenDemo, PortfolioSwitch};

/// The name each demo's folder starts with, under the system's temporary folder.
const FOLDER_PREFIX: &str = "folioneer-demo-";

/// DEM-018 — what the interface is told about the demo.
#[derive(Debug, Clone, Serialize, Type, PartialEq)]
pub struct DemoState {
    /// Whether a demo exists for the portfolio's country (DEM-011).
    pub available: bool,
    /// Whether the demo is open.
    pub open: bool,
    /// The demo's date, `YYYY-MM-DD` (DEM-017).
    pub date: String,
}

/// Opens and leaves the demo.
pub struct DemoPortfolio {
    switch: Arc<PortfolioSwitch>,
    /// Where a demo's database is made: the system's temporary folder.
    folder: PathBuf,
    /// The user's portfolio's country, read when asked (ACC-041A).
    portfolio_country: Arc<dyn PortfolioCountrySource>,
    event_bus: Option<Arc<SideEffectEventBus>>,
}

impl DemoPortfolio {
    /// The demo, made under `folder`, offered for the country `portfolio_country` reads.
    pub fn new(
        switch: Arc<PortfolioSwitch>,
        folder: PathBuf,
        portfolio_country: Arc<dyn PortfolioCountrySource>,
    ) -> Self {
        Self {
            switch,
            folder,
            portfolio_country,
            event_bus: None,
        }
    }

    /// Tells the window when the demo opens or is left (DEM-018).
    pub fn with_event_bus(mut self, bus: Arc<SideEffectEventBus>) -> Self {
        self.event_bus = Some(bus);
        self
    }

    /// DEM-015 — the demos a previous run left behind, when it ended without leaving one (a
    /// crash, a kill), are removed: a launch starts on the user's portfolio. Called once at
    /// launch, before any demo opens.
    pub fn sweep_leftovers(&self) {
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

    /// DEM-011 — a demo exists for the portfolio's country: today France's alone.
    /// A country that cannot be read offers none.
    async fn available(&self) -> bool {
        match self.portfolio_country.portfolio_country().await {
            Ok(country) => country == COUNTRY,
            Err(error) => {
                tracing::error!(target: BACKEND, err = ?error, "the portfolio's country could not be read: no demo is offered");
                false
            }
        }
    }

    /// DEM-018 — whether a demo is available, whether it is open, and its date.
    pub async fn state(&self) -> DemoState {
        DemoState {
            available: self.available().await,
            open: self.switch.is_open(),
            date: demo_date().format("%Y-%m-%d").to_string(),
        }
    }

    /// DEM-010 to DEM-016 — makes the demo's database, read-only, and puts it in use.
    pub async fn open(&self) -> Result<(), DemoError> {
        if !self.available().await {
            return Err(DemoError::NotAvailable);
        }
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
        let made = tokio::task::spawn_blocking(move || runtime.block_on(made(&target)))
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
    pub fn leave(&self) -> Result<(), DemoError> {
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
async fn made(folder: &std::path::Path) -> anyhow::Result<Arc<Database>> {
    std::fs::create_dir_all(folder)?;
    let writable = Database::new(folder.to_path_buf()).await?;
    record(&writable).await?;
    writable.pool.close().await;
    Ok(Arc::new(Database::open_read_only(folder).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn use_case(country: &'static str) -> (DemoPortfolio, Arc<PortfolioSwitch>, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let switch = Arc::new(PortfolioSwitch::default());
        let uc = DemoPortfolio::new(
            Arc::clone(&switch),
            folder.path().to_path_buf(),
            Arc::new(Fixed(country)),
        );
        (uc, switch, folder)
    }

    /// A portfolio whose country is set once and for all.
    struct Fixed(&'static str);

    #[async_trait::async_trait]
    impl PortfolioCountrySource for Fixed {
        async fn portfolio_country(&self) -> anyhow::Result<String> {
            Ok(self.0.to_string())
        }
    }

    // DEM-011-E1, DEM-018 — a French portfolio opens the French demo; the interface is told.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_011_e1_a_french_portfolio_opens_the_french_demo() {
        let (uc, switch, _folder) = use_case("FR");
        assert!(uc.state().await.available);
        uc.open().await.unwrap();
        assert!(uc.state().await.open);
        let demo = switch.demo().unwrap();
        let accounts = demo
            .services
            .app_state
            .account_service
            .get_all()
            .await
            .unwrap();
        let names: Vec<_> = accounts.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names.len(), 3, "{names:?}");
        assert!(names.contains(&"PEA"));
        assert!(names.contains(&"Compte-titres"));
        assert!(names.contains(&"Assurance vie"));
    }

    // DEM-010 — the demo holds the shares its dataset names: 120 Atlas in the PEA.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_010_the_demo_holds_whole_shares() {
        let (uc, switch, _folder) = use_case("FR");
        uc.open().await.unwrap();
        let demo = switch.demo().unwrap();
        let first_purchase = sqlx::query_scalar::<_, i64>(
            "SELECT quantity FROM transactions WHERE transaction_type = 'Purchase' ORDER BY date LIMIT 1",
        );
        let bought = first_purchase
            .fetch_one(&demo.services.app_state.db.pool)
            .await
            .unwrap();
        assert_eq!(
            bought as i128,
            120 * crate::shared::domain::quantity::QUANTITY_UNIT
        );
    }

    // DEM-011-E2 — another country has no demo: opening is refused.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_011_e2_a_german_portfolio_has_no_demo() {
        let (uc, switch, _folder) = use_case("DE");
        assert!(!uc.state().await.available);
        assert_eq!(uc.open().await, Err(DemoError::NotAvailable));
        assert!(!switch.is_open());
    }

    // DEM-019 — opening twice and leaving twice are refused, and change nothing.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_019_opening_twice_and_leaving_twice_are_refused() {
        let (uc, switch, _folder) = use_case("FR");
        assert_eq!(uc.leave(), Err(DemoError::NotOpen));
        uc.open().await.unwrap();
        assert_eq!(uc.open().await, Err(DemoError::AlreadyOpen));
        assert!(switch.is_open());
        uc.leave().unwrap();
        assert_eq!(uc.leave(), Err(DemoError::NotOpen));
        assert!(!switch.is_open());
    }

    // DEM-020 — the demo's database is read-only: nothing can be written in it.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_020_the_demo_database_takes_no_write() {
        let (uc, switch, _folder) = use_case("FR");
        uc.open().await.unwrap();
        let demo = switch.demo().unwrap();
        let written = sqlx::query("DELETE FROM accounts")
            .execute(&demo.services.app_state.db.pool)
            .await;
        assert!(written.is_err());
    }

    // DEM-016, DEM-017-E1 — through the switch, a read answers from the demo, at its date.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_016_dem_017_a_read_answers_from_the_demo_at_its_date() {
        let (uc, switch, _folder) = use_case("FR");
        uc.open().await.unwrap();
        let mine = tempfile::tempdir().unwrap();
        let user = DemoServices::over(Arc::new(
            Database::new(mine.path().to_path_buf()).await.unwrap(),
        ));
        let user = &user.account_summary;
        let read = crate::in_portfolio!(switch, user, account_summary, |summaries| {
            summaries.get_account_summaries().await
        });
        let read = read.unwrap();
        assert_eq!(read.summaries.len(), 3);
        // DEM-017-E1 — the demo's read takes its date as today, so its year to date stops
        // there; the user's read takes this computer's.
        let read_at = crate::in_portfolio!(switch, user, account_summary, |_summaries| {
            crate::core::today()
        });
        assert_eq!(read_at, demo_date());
        // DEM-013 — once the demo is left, the same read answers from the user's portfolio.
        uc.leave().unwrap();
        let mine = crate::in_portfolio!(switch, user, account_summary, |summaries| {
            summaries.get_account_summaries().await
        });
        let mine = mine.unwrap();
        assert!(mine.summaries.is_empty());
        let read_at = crate::in_portfolio!(switch, user, account_summary, |_summaries| {
            crate::core::today()
        });
        assert_eq!(read_at, chrono::Local::now().date_naive());
    }

    // DEM-018 — opening publishes `DemoOpened`, leaving `DemoLeft`; a refused one publishes
    // nothing.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_018_opening_and_leaving_are_published() {
        let (demo, _switch, _folder) = use_case("FR");
        let bus = Arc::new(SideEffectEventBus::new());
        let mut events = bus.subscribe();
        let demo = demo.with_event_bus(Arc::clone(&bus));
        demo.open().await.unwrap();
        let _ = demo.open().await;
        demo.leave().unwrap();
        let _ = demo.leave();
        assert_eq!(events.drain(), vec![Event::DemoOpened, Event::DemoLeft]);
    }

    // DEM-019A — a demo that cannot be made is refused, and the user's portfolio stays open.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_019a_a_demo_that_cannot_be_made_is_refused() {
        let place = tempfile::tempdir().unwrap();
        // A file where the demos' folder should be: nothing can be made under it.
        let not_a_folder = place.path().join("taken");
        std::fs::write(&not_a_folder, b"").unwrap();
        let switch = Arc::new(PortfolioSwitch::default());
        let demo = DemoPortfolio::new(Arc::clone(&switch), not_a_folder, Arc::new(Fixed("FR")));
        assert_eq!(demo.open().await, Err(DemoError::Unreadable));
        assert!(!switch.is_open());
    }

    // DEM-015 — a demo a previous run left behind is removed at launch; nothing else is.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_015_a_demo_left_behind_is_removed_at_launch() {
        let (demo, _switch, folder) = use_case("FR");
        let leftover = folder.path().join("folioneer-demo-left-behind");
        std::fs::create_dir_all(leftover.join("inner")).unwrap();
        let other = folder.path().join("someone-else");
        std::fs::create_dir_all(&other).unwrap();
        demo.sweep_leftovers();
        assert!(!leftover.exists());
        assert!(other.exists());
    }

    // DEM-012-E1 — leaving the demo removes it, and its folder with it.
    #[tokio::test(flavor = "multi_thread")]
    async fn dem_012_e1_leaving_removes_the_demo() {
        let (uc, switch, folder) = use_case("FR");
        uc.open().await.unwrap();
        uc.leave().unwrap();
        assert!(switch.demo().is_none());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
