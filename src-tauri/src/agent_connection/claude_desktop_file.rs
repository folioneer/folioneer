//! #1555 — the file each release carries for Claude Desktop (`scripts/mcpb-bundle.py`): opened
//! there, it connects Folioneer with nothing to type. It names the program where the Windows
//! installer and the `.deb` put it, so it serves no other installation.

use std::path::Path;

/// Where the releases keep their files.
const RELEASE_FILES: &str = "https://github.com/folioneer/folioneer/releases/download";

/// The program as each installation the file serves puts it: the `.deb`, then the Windows
/// installer, under the user's folder `home`.
fn installed_programs(product: &str, home: &str) -> [String; 2] {
    let binary = env!("CARGO_PKG_NAME");
    [
        format!("/usr/bin/{binary}"),
        format!("{home}\\AppData\\Local\\{product}\\{binary}.exe"),
    ]
}

/// The address of `version`'s file, or none when `program` is not where the file looks for it.
pub(crate) fn address(
    program: &str,
    home: Option<&Path>,
    product: &str,
    version: &str,
) -> Option<String> {
    let home = home.and_then(Path::to_str).unwrap_or_default();
    installed_programs(product, home)
        .iter()
        // Windows reads a path without its case.
        .any(|installed| installed.eq_ignore_ascii_case(program))
        .then(|| format!("{RELEASE_FILES}/v{version}/{product}-{version}.mcpb"))
}

#[cfg(test)]
#[path = "claude_desktop_file_tests.rs"]
mod tests;
