"""Tests for the tag rules of `.claude/settings.json` (#1370) — run with `just test-scripts`.

Claude Code alone applies these rules: `matches` is a model of what its documentation says of
a Bash rule (code.claude.com/docs/en/permissions). `*` stands for any text, spaces included; a
rule whose only `*` ends it after a space also matches the command without argument.
"""

import json
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def matches(rule: str, command: str) -> bool:
    if rule.endswith(" *") and rule.count("*") == 1 and command == rule[:-2]:
        return True
    pattern = ".*".join(re.escape(part) for part in rule.split("*"))
    return re.fullmatch(pattern, command, re.DOTALL) is not None


def bash_rules(kind: str) -> list[str]:
    settings = json.loads((ROOT / ".claude/settings.json").read_text(encoding="utf-8"))
    return [
        rule[len("Bash(") : -1]
        for rule in settings["permissions"][kind]
        if rule.startswith("Bash(")
    ]


def refused(command: str) -> bool:
    return any(matches(rule, command) for rule in bash_rules("deny"))


def allowed(command: str) -> bool:
    return not refused(command) and any(
        matches(rule, command) for rule in bash_rules("allow")
    )


class TagPermissions(unittest.TestCase):
    # #1370 — each form was seen to create or delete a tag in a throwaway repository.
    def test_1370_every_form_that_creates_or_deletes_a_tag_is_refused(self):
        for command in (
            "git tag v9",
            "git tag other-name",
            "git tag -a v9 -m text",
            "git tag -am text v9",
            "git tag -im text v9",
            "git tag --mes text v9",
            "git tag --no-sign v9",
            "git tag --create-reflog v9",
            "git tag --cleanup=strip v9",
            "git tag --trailer=a:b v9",
            "git tag --sort=refname v9",
            "git tag --column v9",
            "git tag -- v9",
            "git tag -d v9",
            "git tag --del v9",
            "git -C . tag v9",
            "git -c user.name=x tag v9",
            "git --no-pager tag v9",
            "git --git-dir=.git tag -d v9",
        ):
            with self.subTest(command=command):
                self.assertTrue(refused(command))

    # #1370 — reading the tags stays possible, by a command that can only read.
    def test_1370_the_tags_are_read_without_asking(self):
        for command in (
            "git for-each-ref refs/tags",
            "git for-each-ref --sort=-creatordate --count=3 refs/tags/batch",
            "git show v0.1.0",
        ):
            with self.subTest(command=command):
                self.assertTrue(allowed(command))


if __name__ == "__main__":
    unittest.main()
