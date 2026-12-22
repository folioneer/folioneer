//! Shared infrastructure adapters reused by multiple bounded contexts.

/// Where a build keeps its data and logs — development folders of their own for a debug build.
pub mod app_directories;
/// Writing into a folder the user chose: complete or nothing, never over a file (EXP-014/015).
pub mod chosen_folder;
/// Composition root wiring repositories into application services.
pub mod container;
/// The isolated data folder an E2E run injects (debug builds only).
pub mod e2e_run;
/// Outbound HTTP response helpers.
pub mod http;
/// Opens a link with the browser or the email program.
#[cfg(feature = "app")]
pub mod link_opener;
/// What the user picked in the system's picker, the only paths a command takes.
#[cfg(feature = "app")]
pub mod picked_path;
/// The file that starts the running program again.
pub(crate) mod program_path;
/// Daily fetch scheduler abstraction + platform adapters (SPF-012, SPF-017).
pub mod scheduler;
/// The addresses of Folioneer's site, opened in the browser.
#[cfg(feature = "app")]
pub mod site;
/// Unit of work — one transaction across bounded contexts (ADR-006, B26).
pub mod uow;
/// The lock the application window holds on its data folder while it runs (CLI-030).
pub mod window_lock;
