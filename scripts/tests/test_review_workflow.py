"""Tests on the review workflow's own shell (FLOW-002) — run with `just test-scripts`.

The step that posts a lane's report is shell inside YAML. Its usage-limit test is pulled
out of the file and run on the messages a stopped session really leaves.
"""

import re
import subprocess
import unittest
from pathlib import Path

WORKFLOW = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "review.yml"


def usage_limit_pattern() -> str:
    match = re.search(r'grep -qiE "([^"]+)" <<<"\$last"', WORKFLOW.read_text())
    assert match, "the usage-limit test is no longer in review.yml"
    return match.group(1)


def stopped_by_the_limit(message: str) -> bool:
    return (
        subprocess.run(
            ["grep", "-qiE", usage_limit_pattern()], input=message, text=True
        ).returncode
        == 0
    )


class UsageLimit(unittest.TestCase):
    # FLOW-002 — the message seen on pull request #91, and its siblings.
    def test_a_session_stopped_by_the_usage_limit_is_recognised(self):
        self.assertTrue(
            stopped_by_the_limit("You've hit your session limit · resets 9:10pm (UTC)")
        )
        self.assertTrue(
            stopped_by_the_limit("You've hit your weekly limit · resets Monday")
        )
        self.assertTrue(stopped_by_the_limit("Usage limit reached"))

    # A reviewer that ran and said something else is not excused.
    def test_another_last_message_is_not_a_usage_limit(self):
        self.assertFalse(
            stopped_by_the_limit("I could not find any changed file in my lane.")
        )
        self.assertFalse(
            stopped_by_the_limit("The diff adds a rate limit to the fetch.")
        )
        self.assertFalse(stopped_by_the_limit(""))


def project_tools() -> list[str]:
    block = re.search(r"PROJECT_TOOLS: >-\n((?:\s+.+\n)+?)\s+run: \|", WORKFLOW.read_text())
    assert block, "the session step no longer lists the project's own grants"
    return re.findall(r'"([^"]+)"', block.group(1))


class NamedCommands(unittest.TestCase):
    """DEBT-082 — the reviewers run the commands granted by name, and no other. daneel's
    review-tools.sh grants its helpers and the reading commands of git; the project adds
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
    WRITING = ("rm", "mv", "cp", "chmod", "tee", "sed -i")
    RUNNERS = ("bash", "sh", "python", "python3", "node", "npx", "npm", "cargo", "just", "make")

    def shell_grants(self) -> list[str]:
        return [tool[len("Bash(") : -1] for tool in project_tools() if tool.startswith("Bash(")]

    def test_the_session_is_granted_daneel_s_tools_then_the_project_s(self):
        workflow = WORKFLOW.read_text()
        self.assertIn('tools=$(bash .daneel/plugins/app/scripts/review-tools.sh "$REVIEWER")', workflow)
        self.assertIn('echo "tools=$tools $PROJECT_TOOLS"', workflow)
        self.assertIn("--allowedTools ${{ steps.session.outputs.tools }}", workflow)
        self.assertNotIn("--disallowedTools", workflow)

    def test_every_project_grant_names_one_command_before_its_wildcard(self):
        grants = self.shell_grants()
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

    # #704 — the prompts and helpers come from daneel at a pinned tag, their settings and the
    # project's top-level rules from the base branch: a pull request changes neither.
    def test_the_helpers_come_from_daneel_at_its_pinned_tag(self):
        workflow = WORKFLOW.read_text()
        self.assertRegex(workflow, r"(?m)^  DANEEL_REF: app--v\d+\.\d+\.\d+$")
        checkouts = re.findall(r"repository: phileggel/daneel\n\s+ref: (.+)\n\s+path: \.daneel", workflow)
        self.assertEqual(checkouts, ["${{ env.DANEEL_REF }}"] * 2)

    def test_the_checkout_is_prepared_from_the_base_branch_by_daneel(self):
        workflow = WORKFLOW.read_text()
        self.assertIn(
            'run: bash .daneel/plugins/app/scripts/review-prepare.sh "origin/$BASE" "$RUNNER_TEMP/branch"',
            workflow,
        )
        self.assertIn('bash .daneel/plugins/app/scripts/review-prompt.sh "$REVIEWER" "$RUNNER_TEMP/branch"', workflow)
        self.assertIn("--add-dir ${{ runner.temp }}/branch", workflow)

    # #998 — the spec lives in its own repository: it is checked out at its folder before
    # the checkout is prepared, without leaving its credential behind.
    def test_the_spec_is_checked_out_before_the_checkout_is_prepared(self):
        workflow = WORKFLOW.read_text()
        spec = re.search(
            r"repository: folioneer/folioneer-spec\n\s+ssh-key: \$\{\{ secrets\.SPEC_REPO_KEY \}\}\n"
            r"\s+path: docs/spec\n\s+persist-credentials: false",
            workflow,
        )
        self.assertIsNotNone(spec)
        self.assertLess(spec.start(), workflow.index("run: bash .daneel/plugins/app/scripts/review-prepare.sh"))

    def test_the_web_tools_are_not_granted(self):
        for tool in project_tools():
            self.assertFalse(tool.startswith("Web"), tool)


class StopReason(unittest.TestCase):
    # FLOW-026 — a lane without a report says why it stopped, and the script that reads
    # the session log comes from the base branch, never from the pull request's checkout.
    def test_the_stop_reason_script_is_taken_from_the_base_branch(self):
        text = WORKFLOW.read_text()
        self.assertIn('git show "origin/$BASE:scripts/review-stop-reason.py" > "$RUNNER_TEMP/review-stop-reason.py"', text)
        self.assertIn('python3 "$RUNNER_TEMP/review-stop-reason.py" review-session.json', text)
        self.assertNotIn("python3 scripts/review-stop-reason.py", text)
        self.assertIn("Why it stopped: %s.", text)


if __name__ == "__main__":
    unittest.main()
