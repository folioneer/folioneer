"""Tests for scripts/run-log.sh (#1171) — run with `just test-scripts`."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]

# A script as harness.sh uses run-log.sh: the usage line first, then the log of its run.
RUN = """set -euo pipefail
. "{scripts}/usage-log.sh"
. "{scripts}/run-log.sh"
run_log_start "$1"
echo "test 'replay_keeps_cash' failed"
exit "$2"
"""


class RunLog(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.logs = Path(self.folder.name, "logs")
        self.script = Path(self.folder.name, "run.sh")
        self.script.write_text(RUN.format(scripts=SCRIPTS))

    def run_once(self, code: int, kept: int | None = None) -> subprocess.CompletedProcess:
        env = {**os.environ, "USAGE_LOG": "off"}
        if kept is not None:
            env["RUN_LOGS_KEPT"] = str(kept)
        return subprocess.run(
            ["bash", str(self.script), str(self.logs), str(code)],
            capture_output=True,
            text=True,
            env=env,
        )

    def kept(self) -> list[str]:
        return sorted(path.name for path in self.logs.iterdir())

    # #1171 — the run's output goes to its log as well as to the screen.
    def test_a_run_keeps_its_output_in_a_log_of_its_own(self):
        result = self.run_once(0)
        self.assertEqual(result.returncode, 0)
        self.assertIn("replay_keeps_cash", result.stdout)
        [log] = self.kept()
        self.assertIn("replay_keeps_cash", (self.logs / log).read_text())
        self.assertIn(f"log: {self.logs / log}", result.stdout)

    # #1171 — a failed run's log is still there, and named so, after a second run.
    def test_a_failed_runs_log_survives_the_next_run(self):
        self.assertEqual(self.run_once(101).returncode, 101)
        self.assertEqual(self.run_once(0).returncode, 0)
        logs = self.kept()
        self.assertEqual(len(logs), 2)
        [failed] = [name for name in logs if name.endswith("-failed.log")]
        self.assertIn("replay_keeps_cash", (self.logs / failed).read_text())

    # #1171 — only the last few runs are kept, the newest ones.
    def test_only_the_last_runs_are_kept(self):
        for _ in range(4):
            self.run_once(0, kept=3)
        self.run_once(1, kept=3)
        logs = self.kept()
        self.assertEqual(len(logs), 3)
        self.assertTrue(logs[-1].endswith("-failed.log"))


if __name__ == "__main__":
    unittest.main()
