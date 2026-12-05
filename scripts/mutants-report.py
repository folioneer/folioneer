#!/usr/bin/env python3
"""The mutation sweep's report (`.github/workflows/mutants.yml`), from its shards' output.

    mutants-report.py body <shards dir> <expected shards> <run url> <commit>
        prints the sticky issue's body; exit 0 when every shard measured, 1 when one did not
    mutants-report.py sticky
        reads `gh issue list --json number,body` on stdin and prints the sticky issue's number,
        or nothing when there is none

A shard measured when its folder holds the `measured` file its job writes once cargo-mutants
ended with a result (0, 2 or 3). A folder without it, or no folder, measured nothing: the
report names the shard and what stopped it, above the table.
Exit: 0 or 1 as above · 2 a usage error
"""

import datetime
import json
import re
import sys
from pathlib import Path

MARKER = "<!-- mutants-sweep -->"
LISTED = 150
FAILED_TEST = re.compile(r"^test (\S+) \.\.\. FAILED$", re.M)


def lines_of(folders: list[Path], name: str) -> list[str]:
    """The distinct lines of one outcome file across the shards, sorted."""
    found: set[str] = set()
    for folder in folders:
        path = folder / name
        if path.is_file():
            found.update(line for line in path.read_text(encoding="utf-8", errors="replace").splitlines() if line.strip())
    return sorted(found)


def stopped_by(folder: Path) -> str:
    """What stopped a shard that left output but measured nothing."""
    log = folder / "log" / "baseline.log"
    if log.is_file():
        tests = sorted(set(FAILED_TEST.findall(log.read_text(encoding="utf-8", errors="replace"))))
        if tests:
            return "the unmutated baseline failed — " + ", ".join(f"`{test}`" for test in tests)
    return "stopped before it finished, see its log"


def body(shards: Path, expected: int, run_url: str, commit: str, today: str) -> tuple[str, bool]:
    """The issue's body, and whether every expected shard measured."""
    folders = {
        int(path.name.rsplit("-", 1)[-1]): path
        for path in sorted(shards.glob("mutants-out-*"))
        if path.is_dir() and path.name.rsplit("-", 1)[-1].isdigit()
    }
    measured = [number for number, path in folders.items() if (path / "measured").is_file()]
    causes: dict[str, list[int]] = {}
    for number in sorted(set(range(expected)) | set(folders)):
        if number in measured:
            continue
        cause = stopped_by(folders[number]) if number in folders else "no output kept (cancelled or lost)"
        causes.setdefault(cause, []).append(number)

    counts = {name: lines_of(list(folders.values()), f"{name}.txt") for name in ("caught", "missed", "timeout", "unviable")}
    missed = counts["missed"]
    out = [MARKER, f"## Mutation sweep — {today}", ""]
    if causes:
        silent = sum(len(numbers) for numbers in causes.values())
        out += [f"❌ {silent} of {expected} shards measured nothing — the table counts the others only, see the run.", ""]
        for cause, numbers in sorted(causes.items(), key=lambda item: item[1]):
            label = "shard" if len(numbers) == 1 else "shards"
            out.append(f"- {label} {', '.join(map(str, numbers))}: {cause}")
        out.append("")
    out += [
        "| caught | missed | timeout | unviable | shards measured |",
        "| --- | --- | --- | --- | --- |",
        f"| {len(counts['caught'])} | {len(missed)} | {len(counts['timeout'])} | {len(counts['unviable'])} | {len(measured)} of {expected} |",
        "",
        f"[run]({run_url}) · artifacts `mutants-out-*` · scope `src-tauri/.cargo/mutants.toml`",
    ]
    if missed:
        out += ["", "### Missed (a change in the logic no test notices)", ""]
        out += [f"- {line}" for line in missed[:LISTED]]
        if len(missed) > LISTED:
            out.append(f"- … {len(missed) - LISTED} more in the artifacts")
        out += [
            "",
            "### Ready to file as a `task` issue",
            "",
            "```",
            f"Title: {len(missed)} surviving mutants in the logic code",
            f"Found by: mutation sweep ({run_url})",
            f"Where: the files listed in the sweep issue, branch `main` @ `{commit}`",
            "Observation: each missed mutant is a change the suite does not notice; the test that should catch it is missing or asserts too little.",
            "```",
        ]
    return "\n".join(out) + "\n", not causes


def sticky(issues: list[dict]) -> int | None:
    """The oldest open issue whose body opens with the marker: one that quotes it is not it."""
    numbers = [issue["number"] for issue in issues if (issue.get("body") or "").startswith(MARKER)]
    return min(numbers, default=None)


def main(argv: list[str], stdin=sys.stdin) -> int:
    if argv[:1] == ["body"] and len(argv) == 5 and argv[2].isdigit():
        today = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d")
        text, complete = body(Path(argv[1]), int(argv[2]), argv[3], argv[4], today)
        sys.stdout.write(text)
        return 0 if complete else 1
    if argv == ["sticky"]:
        number = sticky(json.load(stdin))
        if number is not None:
            print(number)
        return 0
    print(__doc__.strip().split("\n\n")[1], file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
