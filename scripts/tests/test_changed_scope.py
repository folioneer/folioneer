"""Tests for scripts/changed-scope.sh — a changed file gets the local check that covers
it — run with `just test-scripts`."""

import subprocess
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "changed-scope.sh"


class ChangedScope(unittest.TestCase):
    def test_each_path_gets_the_scope_whose_check_covers_it(self):
        scopes = {
            "arch-allowlist.json": "frontend",
            ".claude/daneel.json": "frontend",
            "src/App.tsx": "frontend",
            "src-tauri/tauri.conf.json": "backend",
            "rust-toolchain.toml": "backend",
            "docs/workflow.md": "docs",
            "scripts/check.py": "none",
            "src/bindings.ts": "both",
            "coverage-gates.json\nsrc-tauri/src/app/run.rs": "both",
        }
        for paths, scope in scopes.items():
            with self.subTest(paths):
                result = subprocess.run(["bash", str(SCRIPT)], input=paths + "\n", capture_output=True, text=True, check=True)
                self.assertEqual(result.stdout.strip(), scope)


if __name__ == "__main__":
    unittest.main()
