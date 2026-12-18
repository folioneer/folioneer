"""Tests on the review workflow (DEBT-082, #704, #998) — run with `just test-scripts`.

The lanes, the session and its report are daneel's actions at one pinned release; what
this file checks is what the project adds: the pin, its own grants and the spec checkout.
"""

import re
import unittest
from pathlib import Path

WORKFLOW = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "review.yml"


def project_tools() -> list[str]:
    block = re.search(r"tools: >-\n((?:\s+\".+\n)+)", WORKFLOW.read_text())
    assert block, "the review step no longer lists the project's own grants"
    return re.findall(r'"([^"]+)"', block.group(1))


class NamedCommands(unittest.TestCase):
    """DEBT-082 — the reviewers run the commands granted by name, and no other. daneel's
    review action grants its helpers and the reading commands of git; the project adds
    the text tools its lanes pipe into, and only those."""

    REACHING_OUT = (
        "gh",
        "curl",
        "wget",
        "ssh",
        "scp",
        "nc",
        "git",
    )
    # #1052 — `sort -o`, `uniq IN OUT` and `sed` (`-n 'w FILE'`, `-i`) write a file too: sed is refused whole.
    WRITING = ("rm", "mv", "cp", "chmod", "tee", "sed", "sort", "uniq")
    RUNNERS = ("bash", "sh", "python", "python3", "node", "npx", "npm", "cargo", "just", "make")

    def shell_grants(self) -> list[str]:
        return [tool[len("Bash(") : -1] for tool in project_tools() if tool.startswith("Bash(")]

    def test_every_project_grant_names_one_command_before_its_wildcard(self):
        grants = self.shell_grants()
        self.assertTrue(grants)
        self.assertEqual(len(grants), len(project_tools()), "the project grants shell commands only")
        for grant in grants:
            self.assertTrue(grant.endswith(" *"), grant)
            command = grant[:-2]
            self.assertTrue(command.strip(), grant)
            self.assertNotIn("*", command, grant)

    def test_no_project_grant_writes_reaches_out_or_runs_code(self):
        """An interpreter, a test runner or a build tool runs files of the checkout with
        everything the runner can do: once it starts, the list constrains nothing."""
        for grant in self.shell_grants():
            first = grant.split()[0]
            for refused in self.WRITING:
                self.assertFalse(grant.startswith(refused + " "), f"{grant} grants {refused}")
            self.assertNotIn(first, self.REACHING_OUT, grant)
            self.assertNotIn(first, self.RUNNERS, grant)
            self.assertNotIn("://", grant)

    def test_the_web_tools_are_not_granted(self):
        for tool in project_tools():
            self.assertFalse(tool.startswith("Web"), tool)


class Concurrency(unittest.TestCase):
    # #1053 — a manual run reviews the pull request its `pr` input names, from any ref: the
    # group names that pull request, so it cancels only that pull request's earlier run.
    def test_the_group_names_the_pull_request(self):
        group = re.search(r"^concurrency:\n\s+group: (.+)$", WORKFLOW.read_text(), re.M)
        self.assertIsNotNone(group)
        self.assertEqual(
            group.group(1),
            "review-${{ github.event.pull_request.number || github.event.inputs.pr }}",
        )


class PinnedRelease(unittest.TestCase):
    # #704 — the reviewers, their prompts and helpers come from one daneel release, pinned
    # by commit with its tag beside it: a pull request moves the pin, never a branch.
    def test_every_action_runs_at_one_commit_of_an_app_release(self):
        pins = re.findall(
            r"uses: phileggel/daneel/plugins/app/actions/(\w+)@([0-9a-f]{40})  # (app--v\d+\.\d+\.\d+)$",
            WORKFLOW.read_text(),
            re.MULTILINE,
        )
        self.assertEqual(sorted(action for action, _, _ in pins), ["checks", "lanes", "review"])
        self.assertEqual(len({(sha, tag) for _, sha, tag in pins}), 1, pins)

    def test_the_lane_job_carries_the_release_s_timeout(self):
        review_job = WORKFLOW.read_text().split("\n  review:\n", 1)[1]
        self.assertRegex(review_job, r"(?m)^    timeout-minutes: 15$")

    # #998 — the spec lives in its own repository: it is checked out at its folder before
    # the review action prepares the checkout, without leaving its credential behind.
    def test_the_spec_is_checked_out_before_the_review_action(self):
        workflow = WORKFLOW.read_text()
        spec = re.search(
            r"repository: folioneer/folioneer-spec\n\s+ssh-key: \$\{\{ secrets\.SPEC_REPO_KEY \}\}\n"
            r"\s+path: docs/spec\n\s+persist-credentials: false",
            workflow,
        )
        self.assertIsNotNone(spec)
        self.assertLess(spec.start(), workflow.index("uses: phileggel/daneel/plugins/app/actions/review@"))


if __name__ == "__main__":
    unittest.main()
