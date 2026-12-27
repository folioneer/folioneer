"""Tests for scripts/mutants-report.py — run with `just test-scripts`."""

import contextlib
import importlib.util
import io
import json
import re
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "mutants_report", Path(__file__).resolve().parents[1] / "mutants-report.py"
)
report = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(report)

RUN = "https://github.com/acme/app/actions/runs/1"
BASELINE = """running 19 tests
test a_profile_is_renamed ... ok
test a_test_of_the_baseline ... FAILED
test result: FAILED. 18 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
"""


def shard(root: Path, number: int, *, measured: bool | str, caught=(), missed=(), baseline: str | None = None) -> None:
    """A shard's folder; `measured` is the line its job writes, True for a bare result."""
    folder = root / f"mutants-out-{number}"
    (folder / "log").mkdir(parents=True)
    (folder / "caught.txt").write_text("".join(f"{line}\n" for line in caught))
    (folder / "missed.txt").write_text("".join(f"{line}\n" for line in missed))
    if measured:
        (folder / "measured").write_text("0\n" if measured is True else f"{measured}\n")
    if baseline is not None:
        (folder / "log" / "baseline.log").write_text(baseline)


class Body(unittest.TestCase):
    def body(self, root: Path, expected: int) -> tuple[str, bool]:
        return report.body(root, expected, RUN, "abc1234", "2026-12-05")

    def test_a_shard_whose_baseline_failed_is_not_counted_and_its_test_is_named_on_top(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured=True, caught=["a.rs:1: x"])
            shard(root, 1, measured=False, baseline=BASELINE)
            text, complete = self.body(root, 2)
        self.assertFalse(complete)
        lines = text.splitlines()
        self.assertEqual(lines[0], report.MARKER)
        self.assertIn("1 of 2 shards measured nothing", lines[3])
        self.assertEqual(lines[5], "- shard 1: the unmutated baseline failed — `a_test_of_the_baseline`")
        self.assertIn("| 1 | 0 | 0 | 0 | 1 of 2 |", text)

    def test_shards_stopped_by_the_same_cause_share_one_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for number in range(3):
                shard(root, number, measured=False, baseline=BASELINE)
            text, complete = self.body(root, 3)
        self.assertFalse(complete)
        self.assertIn("- shards 0, 1, 2: the unmutated baseline failed — `a_test_of_the_baseline`", text)
        self.assertIn("| 0 | 0 | 0 | 0 | 0 of 3 |", text)

    def test_a_shard_that_left_no_output_is_named(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured=True)
            shard(root, 2, measured=False)
            text, complete = self.body(root, 3)
        self.assertFalse(complete)
        self.assertIn("- shard 1: no output kept (cancelled or lost)", text)
        self.assertIn("- shard 2: stopped before it finished, see its log", text)

    def test_a_folder_that_is_no_shard_is_left_out(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured=True)
            (root / "mutants-out-notes").mkdir()
            text, complete = self.body(root, 1)
        self.assertTrue(complete)
        self.assertIn("| 0 | 0 | 0 | 0 | 1 of 1 |", text)

    def test_a_complete_sweep_lists_its_missed_mutants_without_a_warning(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured=True, caught=["a.rs:1: x"], missed=["b.rs:2: y"])
            shard(root, 1, measured=True, caught=["a.rs:1: x", "c.rs:3: z"])
            text, complete = self.body(root, 2)
        self.assertTrue(complete)
        self.assertNotIn("measured nothing", text)
        self.assertIn("| 2 | 1 | 0 | 0 | 2 of 2 |", text)
        self.assertIn("- b.rs:2: y", text)
        self.assertIn("Title: 1 surviving mutants in the logic code", text)

    def test_past_a_hundred_and_fifty_missed_the_rest_is_counted(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured=True, missed=[f"a.rs:{n:03}: x" for n in range(152)])
            text, _ = self.body(root, 1)
        self.assertIn("- a.rs:149: x", text)
        self.assertNotIn("- a.rs:150: x", text)
        self.assertIn("- … 2 more in the artifacts", text)

    def test_a_shard_stopped_at_its_time_limit_keeps_what_it_tested_and_is_named(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured="0 1000 4000 2", caught=["a.rs:1: x", "c.rs:3: z"])
            shard(root, 1, measured="time 1000 17200 200", caught=["d.rs:4: w"], missed=["b.rs:2: y"])
            text, complete = self.body(root, 2)
        self.assertFalse(complete)
        self.assertNotIn("measured nothing", text)
        self.assertIn("❌ shard 1 stopped at its time limit: 198 mutants were not tested.", text)
        self.assertIn("| 3 | 1 | 0 | 0 | 1 of 2 |", text)
        self.assertIn("- b.rs:2: y", text)

    def test_several_shards_stopped_at_their_time_limit_share_the_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured="time 0 60 10", caught=["a.rs:1: x"])
            shard(root, 1, measured="time 0 60 10")
            text, _ = self.body(root, 2)
        self.assertIn("❌ shards 0, 1 stopped at their time limit: 19 mutants were not tested.", text)

    def test_each_shard_is_listed_with_its_mutants_and_its_duration(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured="0 1000 4000 2", caught=["a.rs:1: x", "c.rs:3: z"])
            shard(root, 1, measured="time 1000 17200 200", caught=["d.rs:4: w"], missed=["b.rs:2: y"])
            shard(root, 2, measured=False, baseline=BASELINE)
            text, _ = self.body(root, 3)
        self.assertIn("| shard | mutants tested | minutes | seconds per mutant |", text)
        self.assertIn("| 0 | 2 of 2 | 50 | 1500 |", text)
        self.assertIn("| 1 | 2 of 200 | 270 | 8100 |", text)
        self.assertIn("| 2 | — | — | — |", text)

    def test_a_shard_that_wrote_its_result_alone_is_listed_without_figures(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured=True, caught=["a.rs:1: x"])
            text, complete = self.body(root, 1)
        self.assertTrue(complete)
        self.assertIn("| 0 | 1 | — | — |", text)

    def test_the_command_exits_one_when_a_shard_stopped_at_its_time_limit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured="time 1000 17200 200", caught=["a.rs:1: x"])
            with contextlib.redirect_stdout(io.StringIO()):
                code = report.main(["body", str(root), "1", RUN, "abc1234"])
        self.assertEqual(code, 1)

    def test_the_command_exits_one_when_a_shard_measured_nothing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shard(root, 0, measured=False, baseline=BASELINE)
            with contextlib.redirect_stdout(io.StringIO()) as out:
                code = report.main(["body", str(root), "1", RUN, "abc1234"])
        self.assertEqual(code, 1)
        self.assertTrue(out.getvalue().startswith(report.MARKER))


class Workflow(unittest.TestCase):
    def test_the_count_used_when_no_shard_reports_is_the_matrix_length(self):
        text = (Path(__file__).resolve().parents[2] / ".github/workflows/mutants.yml").read_text(encoding="utf-8")
        matrix = re.search(r"^\s+shard: \[([0-9, ]+)\]$", text, re.M)
        fallback = re.search(r"needs\.mutants\.outputs\.total \|\| '(\d+)'", text)
        self.assertEqual(int(fallback.group(1)), len(matrix.group(1).split(",")))

    def test_a_shard_stops_itself_before_the_job_is_cancelled(self):
        text = (Path(__file__).resolve().parents[2] / ".github/workflows/mutants.yml").read_text(encoding="utf-8")
        limit = int(re.search(r"^    timeout-minutes: (\d+)$", text, re.M).group(1))
        budget = int(re.search(r"MINUTES: \$\{\{ inputs\.minutes \|\| '(\d+)' \}\}", text).group(1))
        self.assertIn('timeout --signal=INT --kill-after=120 "${MINUTES}m" cargo mutants', text)
        self.assertGreaterEqual(limit - budget, 30, "the build's setup, the stop and the upload need the rest")


class Sticky(unittest.TestCase):
    def test_the_oldest_issue_that_opens_with_the_marker_is_the_sticky_one(self):
        issues = [
            {"number": 996, "body": f"{report.MARKER}\n## Mutation sweep — 2026-12-01"},
            {"number": 1004, "body": f"The lookup finds it by its `{report.MARKER}` marker."},
            {"number": 65, "body": f"{report.MARKER}\n## Mutation sweep — 2026-10-04"},
        ]
        self.assertEqual(report.sticky(issues), 65)

    def test_an_issue_that_only_quotes_the_marker_is_not_it(self):
        issues = [{"number": 1004, "body": f"It reads `{report.MARKER}`."}, {"number": 7, "body": None}]
        self.assertIsNone(report.sticky(issues))

    def test_the_command_prints_the_number_or_nothing(self):
        found = json.dumps([{"number": 65, "body": report.MARKER}])
        with contextlib.redirect_stdout(io.StringIO()) as out:
            code = report.main(["sticky"], stdin=io.StringIO(found))
        self.assertEqual((code, out.getvalue()), (0, "65\n"))
        with contextlib.redirect_stdout(io.StringIO()) as out:
            code = report.main(["sticky"], stdin=io.StringIO("[]"))
        self.assertEqual((code, out.getvalue()), (0, ""))


if __name__ == "__main__":
    unittest.main()
