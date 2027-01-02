"""Tests for scripts/e2e.sh — run with `just test-scripts`."""

import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "e2e.sh"


class E2eRuntimeFolderTest(unittest.TestCase):
    """The suite runs in a runtime folder of its own, removed at its end (#1136)."""

    def setUp(self):
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.session = self.base / "session"
        self.session.mkdir(mode=0o700)
        self.seen = self.base / "seen"
        tools = self.base / "bin"
        tools.mkdir()
        # Stands for the bus, xvfb and wdio: says what it was given, and exits as told.
        bus = tools / "dbus-run-session"
        bus.write_text(
            '#!/usr/bin/env bash\n'
            'touch "$XDG_RUNTIME_DIR/a-socket"\n'
            '{ echo "$XDG_RUNTIME_DIR"; stat -c %a "$XDG_RUNTIME_DIR"; echo "$*"; } > "$SEEN"\n'
            'echo "$XDG_DATA_HOME:$XDG_CONFIG_HOME:$XDG_CACHE_HOME" > "$SEEN.homes"\n'
            'exit "$SUITE_EXIT"\n'
        )
        bus.chmod(bus.stat().st_mode | stat.S_IXUSR)
        self.environment = {
            **os.environ,
            "PATH": f"{tools}:{os.environ['PATH']}",
            "XDG_RUNTIME_DIR": str(self.session),
            "XDG_DATA_HOME": str(self.session),
            "SEEN": str(self.seen),
            "USAGE_LOG": str(self.base / "usage.log"),
            "CI": "",
        }

    def run_suite(self, exit_code, *specs):
        done = subprocess.run(
            ["bash", str(SCRIPT), *specs],
            env={**self.environment, "SUITE_EXIT": str(exit_code)},
            capture_output=True,
            text=True,
            check=False,
        )
        folder, mode, arguments = self.seen.read_text().splitlines()
        return done.returncode, Path(folder), mode, arguments

    def test_the_suite_has_a_runtime_folder_of_its_own_removed_at_its_end(self):
        _, folder, mode, _ = self.run_suite(0)

        self.assertNotEqual(folder, self.session)
        self.assertEqual(mode, "700")
        self.assertFalse(folder.exists())
        self.assertEqual(list(self.session.iterdir()), [])

    def test_the_installed_application_shares_no_folder_with_the_suite(self):
        _, folder, _, _ = self.run_suite(0)

        homes = (self.base / "seen.homes").read_text(encoding="utf-8").strip().split(":")
        self.assertEqual(len(set(homes)), 3)
        for home in homes:
            self.assertEqual(Path(home).parent, folder)

    def test_a_suite_that_fails_keeps_its_exit_code_and_leaves_no_folder(self):
        code, folder, _, _ = self.run_suite(3)

        self.assertEqual(code, 3)
        self.assertFalse(folder.exists())

    def test_the_run_is_in_the_usage_log(self):
        self.run_suite(3)

        self.assertRegex((self.base / "usage.log").read_text(), r"e2e\.sh\b.*\b3\b")

    def test_only_the_specs_given_are_run(self):
        _, _, _, arguments = self.run_suite(0, "e2e/smoke.test.ts")

        self.assertTrue(arguments.endswith("wdio.conf.ts --spec e2e/smoke.test.ts"))


if __name__ == "__main__":
    unittest.main()
