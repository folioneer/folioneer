//! Folioneer's site: each page in French under `fr/`, or else in English.
//!
//! `en/` leads to the English pages, at the root: opened there directly, a browser in French
//! would be led to the French ones.

use super::link_opener::open_link;

/// Where every version can be downloaded.
pub const DOWNLOAD_PAGE: &str = "";
/// The getting-started guide.
pub const GUIDE: &str = "guide.html";

/// The address of `page` in French, or else in English.
pub fn address(page: &str, in_french: bool) -> String {
    let language = if in_french { "fr/" } else { "en/" };
    format!("https://www.folioneer.com/{language}{page}")
}

/// Opens `page` in the browser.
pub async fn open(page: &str, in_french: bool) -> std::io::Result<()> {
    let address = address(page, in_french);
    tokio::task::spawn_blocking(move || open_link(&address))
        .await
        .map_err(std::io::Error::other)
        .flatten()
}

#[cfg(test)]
#[path = "site_tests.rs"]
mod tests;
