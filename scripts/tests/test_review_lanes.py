"""Tests for `review.lanes` of .claude/daneel.json — the paths this project adds to the
reviewer lanes — run with `just test-scripts`."""

import json
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LANES = json.loads((ROOT / ".claude" / "daneel.json").read_text())["review"]["lanes"]
TRACKED = subprocess.run(["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.splitlines()


class ReviewLanes(unittest.TestCase):
    def test_each_added_path_names_a_file_that_exists(self):
        for lane, patterns in LANES.items():
            for pattern in patterns:
                with self.subTest(lane=lane, pattern=pattern):
                    self.assertTrue(any(re.search(pattern, path) for path in TRACKED), "no tracked file: renamed or removed?")

    def test_the_security_lane_starts_on_what_opens_the_agents_channel_a_program_or_a_file(self):
        files = [
            "src-tauri/src/agent_connection/channel.rs",
            "src-tauri/src/shared/infrastructure/program_path.rs",
            "src-tauri/src/use_cases/files/csv_import/orchestrator.rs",
            "src-tauri/src/use_cases/support/update_checker/version_install.rs",
            "src-tauri/src/core/portfolio_store.rs",
        ]
        for path in files:
            with self.subTest(path):
                self.assertIn(path, TRACKED)
                self.assertTrue(any(re.search(pattern, path) for pattern in LANES.get("security", [])))


if __name__ == "__main__":
    unittest.main()
