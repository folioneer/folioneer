"""Tests for scripts/usage-review.py — run with `just test-scripts`."""

import importlib.util
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SPEC = importlib.util.spec_from_file_location(
    "usage_review", Path(__file__).resolve().parents[1] / "usage-review.py"
)
usage_review = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(usage_review)

REPORT = """# Review of 1.2.3

## A first portfolio

Finished: yes

## An AI agent

Finished: no — the connection was refused

## Findings

- blocking — accounts: the button does nothing (first/002.png)

## Not covered

- The update of the application.
"""
TITLES = ["A first portfolio", "An AI agent"]


class TheRunIsApart(unittest.TestCase):
    """Nothing of the owner's session passes to the application under review."""

    def test_no_variable_leads_to_the_owners_session(self):
        owners = {"DBUS_SESSION_BUS_ADDRESS": "x", "WAYLAND_DISPLAY": "x", "DISPLAY": ":0",
                  "XDG_DATA_HOME": "/home/owner/.local/share", "HOME": "/home/owner"}
        with mock.patch.dict(os.environ, owners), tempfile.TemporaryDirectory() as folder:
            given = usage_review.isolated_environment(Path(folder), "fr")
        for name in ("DBUS_SESSION_BUS_ADDRESS", "WAYLAND_DISPLAY", "DISPLAY"):
            self.assertNotIn(name, given)
        self.assertFalse([name for name, value in given.items() if value.startswith("/home/owner")])
        self.assertEqual(given["XDG_DATA_HOME"], f"{folder}/home/.local/share")

    def test_a_used_folder_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "left").touch()
            with self.assertRaisesRegex(usage_review.Refused, "not empty"):
                usage_review.start(usage_review.Run(Path(folder)), Path(__file__), "fr")

    def test_nothing_is_deleted_through_a_mount(self):
        with tempfile.TemporaryDirectory() as folder:
            kept = Path(folder) / "doc/owners-file"
            kept.parent.mkdir()
            kept.touch()
            with (
                mock.patch.object(usage_review, "mounts_in", return_value=[str(kept.parent)]),
                mock.patch.object(usage_review.subprocess, "run"),
                mock.patch.object(usage_review.time, "sleep"),
                self.assertRaisesRegex(usage_review.Refused, "still in use"),
            ):
                usage_review.remove(Path(folder))
            self.assertTrue(kept.exists())

    def test_the_agent_is_the_build_under_review_alone(self):
        self.assertEqual(
            usage_review.agent_command("/opt/app --mcp", "/opt/app"), ["/opt/app", "--mcp"]
        )
        for other in ("/usr/bin/app --mcp", "app --mcp", ""):
            with self.subTest(other), self.assertRaises(usage_review.Refused):
                usage_review.agent_command(other, "/opt/app")


class TheMouse(unittest.TestCase):
    """It goes where the last picture showed the control."""

    def test_a_control_is_reached_where_it_was_seen(self):
        run = usage_review.Run(Path("/nowhere"))
        run.state = {"controls": [{"id": "e", "at": [30, 40]}]}
        self.assertEqual(usage_review.point(run, ["1"]), {"origin": "viewport", "x": 30, "y": 40})
        self.assertEqual(usage_review.point(run, ["5", "6"])["x"], 5)
        with self.assertRaisesRegex(usage_review.Refused, "no control 2"):
            usage_review.point(run, ["2"])


class TheReport(unittest.TestCase):
    """A review that is not whole never reads as "nothing found"."""

    def problems(self, report: str) -> list[str]:
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "first").mkdir()
            (Path(folder) / "first/002.png").touch()
            return usage_review.report_problems(report, TITLES, Path(folder))

    def test_a_whole_report_has_no_problem(self):
        self.assertEqual(self.problems(REPORT), [])

    def test_what_is_missing_is_named(self):
        cases = {
            "journey missing: An AI agent": ("## An AI agent", "## Another"),
            "journey without its": ("Finished: yes", "It went well"),
            "journey not finished, with no reason": (" — the connection was refused", ""),
            "section missing or empty: Not covered": ("- The update of the application.", ""),
            "finding without a picture": (" (first/002.png)", ""),
            "no such picture: first/003.png": ("002.png", "003.png"),
        }
        for problem, (there, instead) in cases.items():
            with self.subTest(problem):
                found = self.problems(REPORT.replace(there, instead))
                self.assertEqual(len(found), 1, found)
                self.assertIn(problem, found[0])

    def test_the_journeys_are_read_from_their_document(self):
        titles = usage_review.journeys(usage_review.JOURNEYS.read_text(encoding="utf-8"))
        self.assertIn("A first portfolio, in German", titles)


if __name__ == "__main__":
    unittest.main()
