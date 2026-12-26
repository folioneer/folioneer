#!/usr/bin/env python3
"""Enforce the architecture rules that can be checked mechanically.

    python3 scripts/arch-check.py                    # check, exit 1 on any violation
    python3 scripts/arch-check.py --write-allowlist  # record today's state, no section's total higher

Rules (frontend under `src/`, backend under `src-tauri/src/`); the missing numbers are
rules daneel's `arch-check.py` checks on each pull request (`Common rules`):

  A7  feature code derives nothing: no `.reduce(`; `Math.` usage is frozen per
      file in the allowlist (display rounding and documented previews)
  A9  a use case depends on no bounded context's infrastructure outside its
      test modules: no `repository` / `infrastructure` module path and no
      concrete implementation a context defines (`Sqlite…`, `Fs…`); repository
      traits and services are allowed (B24). A composition root that wires
      the implementations (`use_cases/market_data/scheduled_fetch/headless.rs`) is exempt.
      daneel's BE-19 sees only the types that implement a `…Repository` trait.
  A12 feature code makes no business decision (F32, ADR-027): no `validate*.ts`
      file, and no `.sort(` / `.filter(` outside a hook (`use*.ts`) or a presenter
      (`presenter.ts`, `*Presenter.ts`), where the window orders and filters the
      rows the core returned; today's sites are frozen per file in the allowlist
      and may only disappear
  A13 a bounded context and a use case carry no date as text: a field, a parameter
      or a variable whose name says a date (`date`, `price_date`, `today`, `as_of`,
      `acquired_on`…) typed `String` or `&str`, alone or in an `Option`, a `Vec` or a
      slice. `api.rs`, where the text comes in, and `repository/`, where a row holds its
      written form (ADR-028), are not read. Frozen per file. Not
      seen: a returned date, the key of a map, the `from` and `to` of a range (they
      also name accounts and currencies)
  A14 no new `too_many_arguments` allowance in a bounded context or a use case (B32);
      frozen per file
  A15 the text of a line the window logs is one string literal, its values after it
      (F15, REP-020); the core's lines are read by `rep_020_no_text_of_the_log_holds_a_value`

The allowlist is a ratchet: a count above its recorded value fails, a count
below it fails too until `--write-allowlist` lowers the record. Code that moves
takes its debt along: the script records it under its new file, and refuses a
section whose total grows.
"""

import argparse
import importlib.util
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALLOWLIST = ROOT / "arch-allowlist.json"
FRONTEND = ROOT / "src"
FEATURES = FRONTEND / "features"
BACKEND = ROOT / "src-tauri" / "src"
CONTEXTS = BACKEND / "context"
USE_CASES = BACKEND / "use_cases"

# The allowlist's sections: rule, what is counted.
SECTIONS = {
    "math_usage": ("A7", "`Math.` uses"),
    "decision_sites": ("A12", "business decisions"),
    "text_dates": ("A13", "dates carried as text"),
    "argument_allowances": ("A14", "`too_many_arguments` allowances"),
}
TEXT_DATE = re.compile(
    r"\b(?:\w*_)?(?:dates?|today|as_of|(?:acquired|held|stored)_on)\s*:\s*"
    r"(?:&\s*(?:'\w+\s+)?|mut\s+|\[|(?:Option|Vec)<)*(?:String|str)\b"
)


def _load_strip_tests():
    """`coverage-strip-tests.py`, which knows where a Rust file's test items are."""
    path = Path(__file__).resolve().parent / "coverage-strip-tests.py"
    spec = importlib.util.spec_from_file_location("coverage_strip_tests", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


strip_tests = _load_strip_tests()


def without_comments(line: str) -> str:
    """Drop a trailing `//` comment and whole-line block-comment continuations."""
    stripped = line.lstrip()
    if stripped.startswith(("//", "/*", "*")):
        return ""
    return re.sub(r"//.*$", "", line)


def without_strings(line: str) -> str:
    """Blank the contents of string literals so their characters are not counted."""
    return re.sub(r'"(?:[^"\\]|\\.)*"|\'(?:[^\'\\]|\\.)*\'|`(?:[^`\\]|\\.)*`', '""', line)


def rel(path: Path) -> str:
    return path.relative_to(ROOT).as_posix()


def is_test(path: Path) -> bool:
    return ".test." in path.name or ".spec." in path.name or "__preview__" in path.parts


def frontend_sources(base: Path):
    for path in sorted(base.rglob("*.ts*")):
        if path.suffix in (".ts", ".tsx") and not is_test(path) and path.name != "bindings.ts":
            yield path


def production_lines(path: Path):
    """Yield (line_number, line) for everything outside the file's `#[cfg(test)]` items."""
    tests = strip_tests.test_module_ranges(path)
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not any(first <= number <= last for first, last in tests):
            yield number, line


# --- rules -----------------------------------------------------------------


A9_COMPOSITION_ROOTS = {"src-tauri/src/use_cases/market_data/scheduled_fetch/headless.rs"}


def context_implementations() -> set[str]:
    """The concrete infrastructure types the bounded contexts define."""
    names = set()
    for path in CONTEXTS.rglob("*.rs"):
        names.update(re.findall(r"pub struct ((?:Sqlite|Fs)\w+)", path.read_text(encoding="utf-8")))
    return names


def a9_use_cases_call_services() -> list[str]:
    implementations = context_implementations()
    hits = []
    for path in sorted(USE_CASES.rglob("*.rs")):
        if rel(path) in A9_COMPOSITION_ROOTS or path.name.endswith("_tests.rs"):
            continue
        for number, line in production_lines(path):
            for match in re.finditer(r"crate::context::(\w+)::(repository|infrastructure)\b", line):
                hits.append(
                    f"A9 {rel(path)}:{number}: imports `{match.group(1)}::{match.group(2)}` — use a trait or service"
                )
            for name in sorted(set(re.findall(r"\b(?:Sqlite|Fs)\w+", line)) & implementations):
                hits.append(f"A9 {rel(path)}:{number}: uses the implementation `{name}` — use a trait or service")
    return hits


def a7_derivation() -> tuple[list[str], dict[str, int]]:
    hits = []
    math_counts: dict[str, int] = {}
    for path in frontend_sources(FEATURES):
        for number, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            line = without_strings(without_comments(raw))
            if ".reduce(" in line:
                hits.append(f"A7 {rel(path)}:{number}: `.reduce(` — aggregation belongs to the backend")
            if "Math." in line:
                math_counts[rel(path)] = math_counts.get(rel(path), 0) + 1
    return hits, math_counts


def count_in_backend(
    pattern: re.Pattern, skipped: tuple[str, ...] = (), skipped_folders: tuple[str, ...] = ()
) -> dict[str, int]:
    """Matches of `pattern` per production file of the contexts and the use cases."""
    counts: dict[str, int] = {}
    for path in sorted([*CONTEXTS.rglob("*.rs"), *USE_CASES.rglob("*.rs")]):
        if path.name in skipped or path.name.endswith("_tests.rs"):
            continue
        if any(folder in path.parts for folder in skipped_folders):
            continue
        count = sum(len(pattern.findall(without_comments(line))) for _, line in production_lines(path))
        if count:
            counts[rel(path)] = count
    return counts


def a13_text_dates() -> dict[str, int]:
    return count_in_backend(TEXT_DATE, skipped=("api.rs",), skipped_folders=("repository",))


def a14_argument_allowances() -> dict[str, int]:
    return count_in_backend(re.compile(r"clippy::too_many_arguments"))


LOGGER_CALL = re.compile(r"\blogger\.(?:trace|debug|info|warn|error)\(")
# One string, then nothing or a comma: a template or anything added to the string is refused.
LITERAL_TEXT = re.compile(r'\s*"(?:[^"\\\n]|\\.)*"\s*[,)]')


def a15_window_log_texts() -> tuple[list[str], int]:
    """The log calls of the window whose text may hold a value, and how many calls were read."""
    hits, read = [], 0
    for path in frontend_sources(FRONTEND):
        source = path.read_text(encoding="utf-8")
        for call in LOGGER_CALL.finditer(source):
            read += 1
            if not LITERAL_TEXT.match(source, call.end()):
                number = source.count("\n", 0, call.start()) + 1
                hits.append(
                    f"A15 {rel(path)}:{number}: the log text is not one string literal — "
                    "give the value after it"
                )
    return hits, read


# --- allowlist ratchet -----------------------------------------------------


def ratchet_counts(rule: str, label: str, actual: dict[str, int], recorded: dict[str, int]) -> list[str]:
    hits = []
    for file, count in sorted(actual.items()):
        allowed = recorded.get(file, 0)
        if count > allowed:
            hits.append(f"{rule} {file}: {count} {label} (allowlist records {allowed})")
        elif count < allowed:
            hits.append(f"{rule} {file}: {count} {label}, allowlist records {allowed} — run --write-allowlist")
    for file in sorted(set(recorded) - set(actual)):
        hits.append(f"{rule} {file}: no {label} left, allowlist still records {recorded[file]} — run --write-allowlist")
    return hits


def orders_rows(path: Path) -> bool:
    """ADR-027 — a hook or a presenter orders and filters the rows the core returned."""
    return bool(re.match(r"use[A-Z].*\.tsx?$|presenter\.ts$|.*Presenter\.ts$", path.name))


def a12_decision_sites() -> dict[str, int]:
    """Business decisions left in feature code, counted per file."""
    counts: dict[str, int] = {}
    for path in frontend_sources(FEATURES):
        count = 1 if re.match(r"validate.*\.ts$", path.name) else 0
        for line in ([] if orders_rows(path) else path.read_text(encoding="utf-8").splitlines()):
            count += len(re.findall(r"\.(?:sort|filter)\(", without_strings(without_comments(line))))
        if count:
            counts[rel(path)] = count
    return counts


def current_state() -> dict[str, dict[str, int]]:
    _, math_counts = a7_derivation()
    return {
        "math_usage": dict(sorted(math_counts.items())),
        "decision_sites": dict(sorted(a12_decision_sites().items())),
        "text_dates": dict(sorted(a13_text_dates().items())),
        "argument_allowances": dict(sorted(a14_argument_allowances().items())),
    }


def sections_on_main() -> set[str] | None:
    """The allowlist sections recorded on main; None when main's copy cannot be read.

    A section may be seeded only when main has never recorded it — a key deleted on a
    branch is still judged against main, so it cannot launder growth.
    """
    for ref in ("origin/main", "main"):
        result = subprocess.run(
            ["git", "show", f"{ref}:{ALLOWLIST.name}"],
            cwd=ALLOWLIST.parent, capture_output=True, text=True, check=False,
        )
        if result.returncode == 0:
            return set(json.loads(result.stdout))
    return None


def write_allowlist(state: dict, recorded: dict) -> int:
    if not ALLOWLIST.exists():
        recorded = state  # first run freezes today's state; the ratchet starts here
    grew, moved = [], []
    on_main = sections_on_main()
    for section in SECTIONS:
        if section not in recorded and on_main is not None and section not in on_main:
            continue  # a rule new since main: its first freeze is today's state
        before = recorded.get(section, {})
        higher = [
            f"{file} ({section}: {before.get(file, 0)} → {count})"
            for file, count in state[section].items()
            if count > before.get(file, 0)
        ]
        grows = sum(state[section].values()) > sum(before.values())
        (grew if grows else moved).extend(higher)
    if grew:
        print("❌ refusing to write, these would grow — fix the code instead:")
        for item in grew:
            print(f"   {item}")
        return 1
    ALLOWLIST.write_text(json.dumps(state, indent=2) + "\n", encoding="utf-8")
    print(f"✅ {ALLOWLIST.name} rewritten to today's state")
    if moved:
        print("   debt that moved with its code, its section's total no higher:")
        for item in moved:
            print(f"   {item}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--write-allowlist",
        action="store_true",
        help="record the current state in arch-allowlist.json (never raises a section's total)",
    )
    args = parser.parse_args()

    recorded = json.loads(ALLOWLIST.read_text(encoding="utf-8")) if ALLOWLIST.exists() else {}
    state = current_state()
    if args.write_allowlist:
        return write_allowlist(state, recorded)

    reduce_hits, _ = a7_derivation()
    log_hits, _ = a15_window_log_texts()
    hits = reduce_hits + a9_use_cases_call_services() + log_hits
    for section, (rule, label) in SECTIONS.items():
        if section in recorded:
            hits += ratchet_counts(rule, label, state[section], recorded[section])
        else:
            hits.append(f"{rule} {ALLOWLIST.name} has no {section} section yet — run --write-allowlist once")

    if hits:
        print(f"❌ architecture check: {len(hits)} violation(s)")
        for hit in hits:
            print(f"   {hit}")
        return 1
    frozen = ", ".join(f"{sum(recorded[section].values())} {label}" for section, (_, label) in SECTIONS.items())
    print(f"✅ architecture check: A7, A9 and A12–A15 hold (frozen debt: {frozen})")
    return 0


if __name__ == "__main__":
    import usage_log

    usage_log.start()
    sys.exit(main())
