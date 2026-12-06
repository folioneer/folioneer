//! The portfolio in use: the user's, or the demo while it is open (DEM-016). A command reads
//! it once, when it starts, so work already under way keeps the portfolio it began on
//! (DEM-019B); background work — the sync, the scheduled fetch — never reads it (DEM-031).

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use chrono::NaiveDate;

use super::services::DemoServices;

/// The open demo: its services, its date, and the folder its database lives in.
pub struct OpenDemo {
    /// The demo's date, at which every read of it is made (DEM-017).
    pub date: NaiveDate,
    /// The demo's reads (DEM-016).
    pub services: DemoServices,
    /// The folder its database was made in, removed with it.
    pub(super) folder: PathBuf,
}

impl Drop for OpenDemo {
    fn drop(&mut self) {
        // The last read of the demo has ended: its database goes with it.
        if let Err(error) = std::fs::remove_dir_all(&self.folder) {
            tracing::debug!(target: crate::core::BACKEND, err = %error, "the demo's folder was not removed");
        }
    }
}

/// Which portfolio a command reads: `None` is the user's.
#[derive(Default)]
pub struct PortfolioSwitch {
    demo: RwLock<Option<Arc<OpenDemo>>>,
}

impl PortfolioSwitch {
    /// The open demo, if any — taken once by a command, held to its end.
    pub fn demo(&self) -> Option<Arc<OpenDemo>> {
        // A lock poisoned by a panic still holds the portfolio in use: it is read as it is.
        self.demo
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Whether the demo is open.
    pub fn is_open(&self) -> bool {
        self.demo().is_some()
    }

    /// Puts `demo` in use; `false` when one already is (DEM-019).
    pub(super) fn open(&self, demo: Arc<OpenDemo>) -> bool {
        let mut current = self
            .demo
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current.is_some() {
            return false;
        }
        *current = Some(demo);
        true
    }

    /// Puts the user's portfolio back in use; `false` when the demo was not open (DEM-019).
    pub(super) fn leave(&self) -> bool {
        self.demo
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
            .is_some()
    }
}

/// DEM-016, DEM-017 — runs `$body` with `$uc` bound to the user's `$user`, or, while the demo
/// is open, to the demo's `$field`, read as of the demo's date.
#[macro_export]
macro_rules! in_portfolio {
    ($switch:expr, $user:expr, $field:ident, |$uc:ident| $body:block) => {{
        match $switch.demo() {
            Some(demo) => {
                let $uc = &demo.services.$field;
                $crate::core::today::reading_at(demo.date, async $body).await
            }
            None => {
                let $uc = &*$user;
                $body
            }
        }
    }};
}
