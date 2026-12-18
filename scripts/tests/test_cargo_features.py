"""Tests on the backend's dependency features (#1172) — run with `just test-scripts`.

A feature a crate turns on by default is lost with `default-features = false`; what the
application needs of one is declared again here, and checked."""

import tomllib
import unittest
from pathlib import Path

CARGO = Path(__file__).resolve().parents[2] / "src-tauri" / "Cargo.toml"


def dependency(name: str) -> dict:
    manifest = tomllib.loads(CARGO.read_text(encoding="utf-8"))
    declared = manifest["dependencies"][name]
    return declared if isinstance(declared, dict) else {"version": declared}


class SystemProxy(unittest.TestCase):
    """#1172 — behind a proxy set in the Windows or macOS settings, the update check, the
    asset lookup, the prices and the rates go through it: every client reads the system's
    proxy, which reqwest does only with its `system-proxy` feature."""

    def test_the_http_client_reads_the_system_proxy(self):
        self.assertIn("system-proxy", dependency("reqwest").get("features", []))

    def test_the_updater_reads_the_system_proxy(self):
        self.assertIn("system-proxy", dependency("tauri-plugin-updater").get("features", []))


if __name__ == "__main__":
    unittest.main()
