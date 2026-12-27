#!/usr/bin/env python3
"""The mutation sweep's report (`.github/workflows/mutants.yml`), from its shards' output.

    mutants-report.py body <shards dir> <expected shards> <run url> <commit>
        prints the sticky issue's body; exit 0 when every shard tested all its mutants, 1 otherwise
    mutants-report.py sticky
        reads `gh issue list --json number,body` on stdin and prints the sticky issue's number,
        or nothing when there is none

A shard's job writes `measured` in its folder once cargo-mutants ended: one line,
`<result> <started> <ended> <listed>` — cargo-mutants' exit code (0, 2 or 3) or `time` when
the shard stopped itself at its time limit, the two moments in seconds, and the mutants the
shard was given. A folder without it, or no folder, measured nothing: the report names the
shard and what stopped it, above the table. A shard stopped at its time limit keeps what it
tested, and the report says how many mutants it left.
Exit: 0 when every shard tested all its mutants, 1 otherwise · 2 a usage error
"""

import datetime
import json
import re
import sys
from pathlib import Path

MARKER = "<!-- mutants-sweep -->"
LISTED = 150
FAILED_TEST = re.compile(r"^test (\S+) \.\.\. FAILED$", re.M)
OUTCOMES = ("caught", "missed", "timeout", "unviable")


def lines_of(folders: list[Path], *names: str) -> list[str]:
    """The distinct lines of the named outcome files across the shards, sorted."""
    found: set[str] = set()
    for folder in folders:
        for name in names:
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


def figures(folder: Path) -> dict | None:
    """What a shard's `measured` line says, None without one: its result, and where the job
    wrote them, its seconds and the mutants it was given."""
    path = folder / "measured"
    if not path.is_file():
        return None
    words = path.read_text(encoding="utf-8", errors="replace").split()
    read = {"result": words[0] if words else "", "tested": len(lines_of([folder], *[f"{name}.txt" for name in OUTCOMES]))}
    if len(words) == 4 and all(word.isdigit() for word in words[1:]):
        read["seconds"] = max(int(words[2]) - int(words[1]), 0)
        read["listed"] = int(words[3])
    return read


def shard_rows(expected: int, read: dict[int, dict | None]) -> list[str]:
    """The table of the shards: what each tested, in how long."""
    out = ["### Shards", "", "| shard | mutants tested | minutes | seconds per mutant |", "| --- | --- | --- | --- |"]
    for number in sorted(set(range(expected)) | set(read)):
        shard = read.get(number)
        if shard is None:
            out.append(f"| {number} | — | — | — |")
        elif "seconds" not in shard:
            out.append(f"| {number} | {shard['tested']} | — | — |")
        else:
            each = round(shard["seconds"] / shard["tested"]) if shard["tested"] else "—"
            out.append(f"| {number} | {shard['tested']} of {shard['listed']} | {round(shard['seconds'] / 60)} | {each} |")
    return out


def body(shards: Path, expected: int, run_url: str, commit: str, today: str) -> tuple[str, bool]:
    """The issue's body, and whether every expected shard tested all its mutants."""
    folders = {
        int(path.name.rsplit("-", 1)[-1]): path
        for path in sorted(shards.glob("mutants-out-*"))
        if path.is_dir() and path.name.rsplit("-", 1)[-1].isdigit()
    }
    read = {number: figures(path) for number, path in folders.items()}
    late = sorted(number for number, shard in read.items() if shard and shard["result"] == "time")
    measured = [number for number, shard in read.items() if shard and number not in late]
    causes: dict[str, list[int]] = {}
    for number in sorted(set(range(expected)) | set(folders)):
        if read.get(number):
            continue
        cause = stopped_by(folders[number]) if number in folders else "no output kept (cancelled or lost)"
        causes.setdefault(cause, []).append(number)

    counts = {name: lines_of(list(folders.values()), f"{name}.txt") for name in OUTCOMES}
    missed = counts["missed"]
    out = [MARKER, f"## Mutation sweep — {today}", ""]
    if causes:
        silent = sum(len(numbers) for numbers in causes.values())
        out += [f"❌ {silent} of {expected} shards measured nothing — the table counts the others only, see the run.", ""]
        for cause, numbers in sorted(causes.items(), key=lambda item: item[1]):
            label = "shard" if len(numbers) == 1 else "shards"
            out.append(f"- {label} {', '.join(map(str, numbers))}: {cause}")
        out.append("")
    if late:
        left = sum(max(read[number].get("listed", 0) - read[number]["tested"], 0) for number in late)
        label = "shard" if len(late) == 1 else "shards"
        whose = "its" if len(late) == 1 else "their"
        out += [f"❌ {label} {', '.join(map(str, late))} stopped at {whose} time limit: {left} mutants were not tested.", ""]
    out += [
        "| caught | missed | timeout | unviable | shards measured |",
        "| --- | --- | --- | --- | --- |",
        f"| {len(counts['caught'])} | {len(missed)} | {len(counts['timeout'])} | {len(counts['unviable'])} | {len(measured)} of {expected} |",
        "",
        f"[run]({run_url}) · artifacts `mutants-out-*` · scope `src-tauri/.cargo/mutants.toml`",
        "",
        *shard_rows(expected, read),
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
    return "\n".join(out) + "\n", not causes and not late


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
