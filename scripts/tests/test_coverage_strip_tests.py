"""Tests for scripts/coverage-strip-tests.py — a file's inline tests leave the coverage
figure whole — run with `just test-scripts`."""

import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "coverage-strip-tests.py"
SPEC = importlib.util.spec_from_file_location("coverage_strip_tests", SCRIPT)
strip_tests = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(strip_tests)


class TestModuleRanges(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.source = Path(self.dir.name) / "lib.rs"

    def module_holding(self, body):
        """The ranges found in a file whose test module holds `body`, code on each side."""
        self.source.write_text(
            f"fn before() {{}}\n\n#[cfg(test)]\nmod tests {{\n{body}\n}}\n\nfn after() {{}}\n", encoding="utf-8"
        )
        return strip_tests.test_module_ranges(self.source)

    def test_a_module_is_taken_out_whole_whatever_its_braces_are_in(self):
        bodies = {
            "a raw string over several lines": 'const JSON: &str = r#"{\n  "a": "}"\n}}}\n"#;',
            "a string over several lines": 'const TEXT: &str = "one }\n  two \\" }\n  three }";',
            "a byte string": 'const BYTES: &[u8] = br"}\n}";',
            "a char": "const CLOSE: [char; 3] = ['}', '\\'', '\\u{7d}'];",
            "a comment": "// }\n/* }\n } */",
            "a lifetime": "fn first<'a>(all: &'a [&'a str]) -> &'a str { all[0] }",
            "a block": "fn nested() { if true { {} } }",
        }
        for name, body in bodies.items():
            with self.subTest(name):
                last = 4 + len(body.split("\n")) + 1
                self.assertEqual(self.module_holding(body), [(3, last)])

    def test_the_figure_counts_the_code_alone(self):
        module = 'const JSON: &str = r#"}\n"#;\nfn helper() {}'
        self.module_holding(module)
        report = Path(self.dir.name) / "lcov.info"
        report.write_text(
            f"SF:{self.source}\nDA:1,1\nDA:7,5\nDA:10,0\nLF:3\nLH:2\nend_of_record\n", encoding="utf-8"
        )

        self.assertEqual(strip_tests.strip(report), (1, 1))

        kept = report.read_text(encoding="utf-8").splitlines()
        self.assertEqual([line for line in kept if line.startswith(("DA", "LF", "LH"))], ["DA:1,1", "DA:10,0", "LF:2", "LH:1"])


if __name__ == "__main__":
    unittest.main()
