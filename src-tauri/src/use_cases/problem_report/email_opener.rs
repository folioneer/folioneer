//! Opens an email ready to be sent, in the browser or the email program (REP-034, REP-036).

use async_trait::async_trait;

use super::orchestrator::EmailOpener;
use crate::shared::infrastructure::link_opener::open_link;

/// What the operating system opens for a link: the browser, or the email program for a
/// `mailto:` one.
pub struct SystemEmailOpener;

#[async_trait]
impl EmailOpener for SystemEmailOpener {
    async fn open(&self, link: &str) -> std::io::Result<()> {
        let link = link.to_string();
        tokio::task::spawn_blocking(move || open_link(&link))
            .await
            .map_err(std::io::Error::other)?
    }
}
