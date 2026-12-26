"""Tests for scripts/arch-check.py — feature code makes no business decision (A12), the
backend's text dates and argument allowances never grow (A13, A14) — run with
`just test-scripts`."""

import contextlib
import importlib.util
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SCRIPT = Path(__file__).resolve().parents[1] / "arch-check.py"
spec = importlib.util.spec_from_file_location("arch_check", SCRIPT)
arch_check = importlib.util.module_from_spec(spec)
sys.modules["arch_check"] = arch_check
spec.loader.exec_module(arch_check)


class A12DecisionSites(unittest.TestCase):
    def counts(self, files: dict[str, str]) -> dict[str, int]:
        with tempfile.TemporaryDirectory() as root:
            root_path = Path(root)
            features = root_path / "src" / "features"
            for name, text in files.items():
                path = features / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            saved = (arch_check.ROOT, arch_check.FEATURES)
            arch_check.ROOT, arch_check.FEATURES = root_path, features
            try:
                return arch_check.a12_decision_sites()
            finally:
                arch_check.ROOT, arch_check.FEATURES = saved

    # ADR-027 — a hook or a presenter may sort and filter the rows the core returned.
    def test_a_hook_or_a_presenter_may_sort_and_filter(self):
        rows = "export const f = (r: number[]) => r.filter((x) => x > 0).sort();\n"
        self.assertEqual(
            self.counts(
                {
                    "a/useRows.ts": rows,
                    "a/shared/presenter.ts": rows,
                    "a/shared/globalPresenter.ts": rows,
                }
            ),
            {},
        )

    # F32 — a component or any other feature file that sorts or filters is counted.
    def test_a_component_that_sorts_is_counted(self):
        rows = "export const f = (r: number[]) => r.filter((x) => x > 0).sort();\n"
        self.assertEqual(
            self.counts({"a/Rows.tsx": rows, "a/gateway.ts": rows}),
            {"src/features/a/Rows.tsx": 2, "src/features/a/gateway.ts": 2},
        )

    # F32 — a validation file is counted wherever it is.
    def test_a_validation_file_is_counted(self):
        self.assertEqual(
            self.counts({"a/shared/validateRow.ts": "export const ok = true;\n"}),
            {"src/features/a/shared/validateRow.ts": 1},
        )


class BackendDebt(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        backend = self.root / "src-tauri" / "src"
        patched = {
            "ROOT": self.root,
            "ALLOWLIST": self.root / "arch-allowlist.json",
            "FRONTEND": self.root / "src",
            "FEATURES": self.root / "src" / "features",
            "CONTEXTS": backend / "context",
            "USE_CASES": backend / "use_cases",
        }
        patcher = mock.patch.multiple(arch_check, **patched)
        patcher.start()
        self.addCleanup(patcher.stop)

    def write(self, name: str, text: str) -> str:
        path = self.root / "src-tauri" / "src" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return f"src-tauri/src/{name}"

    def run_check(self, *arguments: str) -> tuple[int, str]:
        output = io.StringIO()
        with mock.patch.object(sys, "argv", ["arch-check.py", *arguments]), contextlib.redirect_stdout(output):
            code = arch_check.main()
        return code, output.getvalue()

    # A13 — each way a date is typed as text is counted, what only looks like one is not.
    def test_a_date_carried_as_text_is_counted(self):
        text = (
            "pub struct Row {\n    pub date: String,\n    pub price_date: Option<String>,\n    pub dates: Vec<String>,\n}\n"
            "fn f(today: &str, as_of: Option<&str>, acquired_on: &'a str, _date: &[String]) {}\n"
            "fn g(date: NaiveDate, update: String, from: &str, created_at: String) {}\n"
            "// date: String\n"
        )
        file = self.write("context/account/service.rs", text)
        self.assertEqual(arch_check.a13_text_dates(), {file: 7})

    # A13 — the text a command receives, a row a repository reads and a test are no debt.
    def test_a_command_a_repository_and_a_test_may_carry_a_date_as_text(self):
        field = "fn f(date: String) {}\n"
        self.write("context/account/api.rs", field)
        self.write("context/account/repository/transaction.rs", field)
        self.write("context/account/service_tests.rs", field)
        self.write(
            "use_cases/transfer/orchestrator.rs",
            f'#[cfg(test)]\nmod tests {{\n    const JSON: &str = r#"}}\n"#;\n    {field}}}\n',
        )
        self.assertEqual(arch_check.a13_text_dates(), {})

    # #1478 — the check itself fails on a log text that holds a value.
    def test_1478_a_log_text_that_holds_a_value_fails_the_check(self):
        self.freeze()
        page = self.root / "src" / "Page.tsx"
        page.parent.mkdir(parents=True, exist_ok=True)
        page.write_text("\nlogger.info(`[Page] opened ${name}`);\n", encoding="utf-8")
        code, output = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("A15 src/Page.tsx:2", output)

    # A9 — a test may use an implementation, inline or in a file of its own; the code it tests may not.
    def test_only_a_test_of_a_use_case_may_use_an_implementation(self):
        self.write("context/account/repository.rs", "pub struct SqliteAccountRepository;\n")
        line = "fn f(r: SqliteAccountRepository) {}\n"
        self.write("use_cases/transfer/orchestrator_tests.rs", line)
        self.write("use_cases/transfer/api.rs", f"#[cfg(test)]\nmod tests {{\n    {line}}}\n")
        self.assertEqual(arch_check.a9_use_cases_call_services(), [])
        file = self.write("use_cases/transfer/orchestrator.rs", line)
        self.assertEqual(len(arch_check.a9_use_cases_call_services()), 1)
        self.assertIn(f"{file}:1", arch_check.a9_use_cases_call_services()[0])

    # A13, A14 — the check fails on one more than is frozen, and no option freezes it.
    def test_a_count_above_its_frozen_figure_fails_and_cannot_be_frozen(self):
        one = {"text_dates": "fn f(date: String) {}\n", "argument_allowances": "#[allow(clippy::too_many_arguments)]\n"}
        for section, line in one.items():
            with self.subTest(section):
                file = self.write("use_cases/transfer/orchestrator.rs", line)
                frozen = {**dict.fromkeys(arch_check.SECTIONS, {}), section: {file: 1}}
                arch_check.ALLOWLIST.write_text(json.dumps(frozen), encoding="utf-8")
                self.assertEqual(self.run_check()[0], 0)

                self.write("use_cases/transfer/orchestrator.rs", line * 2)
                code, output = self.run_check()
                self.assertEqual(code, 1)
                self.assertIn(f"{file}: 2 ", output)
                self.assertEqual(self.run_check("--write-allowlist")[0], 1)
                self.assertEqual(json.loads(arch_check.ALLOWLIST.read_text(encoding="utf-8")), frozen)

    def freeze(self, **sections: dict[str, int]) -> dict:
        frozen = {**dict.fromkeys(arch_check.SECTIONS, {}), **sections}
        arch_check.ALLOWLIST.write_text(json.dumps(frozen), encoding="utf-8")
        return frozen

    # #1179 — code that leaves a frozen file takes its debt along: the record follows it.
    def test_debt_moved_to_a_new_file_is_recorded(self):
        line = "fn f(date: String) {}\n"
        old = self.write("use_cases/transfer/orchestrator.rs", line * 2)
        new = self.write("use_cases/transfer/fraction.rs", line)
        self.freeze(text_dates={old: 3})
        self.assertEqual(self.run_check()[0], 1)
        code, output = self.run_check("--write-allowlist")
        self.assertEqual(code, 0)
        self.assertIn(f"{new} (text_dates: 0 → 1)", output)
        self.assertEqual(json.loads(arch_check.ALLOWLIST.read_text(encoding="utf-8"))["text_dates"], {old: 2, new: 1})
        self.assertEqual(self.run_check()[0], 0)

    # #1179 — a move that adds debt is refused, and another section's drop does not pay for it.
    def test_debt_that_grows_while_it_moves_is_refused(self):
        line = "fn f(date: String) {}\n"
        old = self.write("use_cases/transfer/orchestrator.rs", line * 2)
        new = self.write("use_cases/transfer/fraction.rs", line * 2)
        frozen = self.freeze(text_dates={old: 3}, argument_allowances={old: 5})
        code, output = self.run_check("--write-allowlist")
        self.assertEqual(code, 1)
        self.assertIn(f"{new} (text_dates: 0 → 2)", output)
        self.assertEqual(json.loads(arch_check.ALLOWLIST.read_text(encoding="utf-8")), frozen)


class A15WindowLogTexts(unittest.TestCase):
    def refused(self, call: str) -> bool:
        with tempfile.TemporaryDirectory() as root:
            source = Path(root) / "src"
            source.mkdir()
            (source / "Page.tsx").write_text(f"{call};\n", encoding="utf-8")
            with mock.patch.multiple(arch_check, ROOT=Path(root), FRONTEND=source):
                hits, read = arch_check.a15_window_log_texts()
        self.assertEqual(read, 1)
        return bool(hits)

    # #1478, REP-020 — a value filled into the text, or added to it, is refused.
    def test_1478_a_log_text_that_holds_a_value_is_refused(self):
        for call in (
            "logger.info(`[Page] opened ${name}`)",
            'logger.error("[Page] failed: " + error)',
            "logger.warn(message)",
            "logger.error(\n  `[Page] failed ${code}`,\n  { code },\n)",
            'logger.debug("[Page] ".concat(name))',
            "logger.trace()",
        ):
            with self.subTest(call=call):
                self.assertTrue(self.refused(call))

    # F15 — one literal, alone or with its values after it, is accepted.
    def test_1478_a_log_text_with_its_values_beside_it_is_accepted(self):
        for call in (
            'logger.info("[Page] mounted")',
            'logger.error("[Page] failed (again)", { error })',
            'logger.warn(\n  "[Page] said \\"no\\"",\n  { code },\n)',
        ):
            with self.subTest(call=call):
                self.assertFalse(self.refused(call))

    # The check reads the window's real calls: a renamed logger would leave it blind.
    def test_1478_the_window_s_calls_are_found(self):
        hits, read = arch_check.a15_window_log_texts()
        self.assertEqual(hits, [])
        self.assertGreater(read, 100)


if __name__ == "__main__":
    unittest.main()
