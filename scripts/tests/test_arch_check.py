"""Tests for scripts/arch-check.py's A12 — feature code makes no business decision (F32,
ADR-027) — run with `just test-scripts`."""

import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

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


if __name__ == "__main__":
    unittest.main()
