"""Tests on the CI workflows: their triggers (FLOW-012), the spec's checkout (#1002), what
they call of phileggel/tauri-ci (#1041), where the check of main's commits starts (#1476) — run with `just test-scripts`."""

import re
import subprocess
import tempfile
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github" / "workflows"


def pull_request_types(text: str) -> list[str]:
    """Every event type named in a `types:` list of a workflow, inline or as a block."""
    types: list[str] = []
    for inline in re.findall(r"^\s*types:\s*\[([^\]]*)\]", text, re.M):
        types += [name.strip() for name in inline.split(",")]
    for block in re.findall(r"^\s*types:\s*\n((?:\s*-\s*\S+\s*\n)+)", text, re.M):
        types += re.findall(r"-\s*(\S+)", block)
    return types


class PullRequestTriggers(unittest.TestCase):
    # FLOW-012 — editing a pull request's title or body starts no workflow: nothing reads
    # that text, and a run started by an edit cancels the one testing the code.
    def test_no_workflow_runs_when_a_pull_requests_text_is_edited(self):
        workflows = sorted(WORKFLOWS.glob("*.yml"))
        self.assertGreater(len(workflows), 3)
        for workflow in workflows:
            self.assertEqual(
                pull_request_types(workflow.read_text()).count("edited"),
                0,
                workflow.name,
            )

    # Both ways of writing the list are read, so neither hides the trigger.
    def test_both_spellings_of_the_list_are_read(self):
        inline = "on:\n  pull_request:\n    types: [opened, edited, synchronize]\n"
        block = "on:\n  pull_request:\n    types:\n      - opened\n      - edited\n  push:\n"
        self.assertIn("edited", pull_request_types(inline))
        self.assertIn("edited", pull_request_types(block))
        self.assertEqual(pull_request_types("on:\n  push:\n    branches: [main]\n"), [])


def steps_of(job: str, workflow: str) -> dict[str, str]:
    """The steps of one job of a workflow, by name, in order: each with its own lines."""
    text = (WORKFLOWS / workflow).read_text(encoding="utf-8")
    body = re.search(rf"^  {job}:\n(.*?)(?=^  [\w-]+:\n|\Z)", text, re.M | re.S).group(1)
    blocks = re.split(r"^      - name: ", body, flags=re.M)[1:]
    return {block.split("\n", 1)[0]: block for block in blocks}


class SpecCheckout(unittest.TestCase):
    SPEC = "Check the spec out at its folder"
    SAID = "Say which spec commit was read"

    # #1002 — a run that a spec push turned red names the spec commit it read.
    def test_a_job_that_reads_the_spec_says_which_commit(self):
        steps = steps_of("mutants", "mutants.yml")
        names = list(steps)
        self.assertEqual(names.index(self.SAID), names.index(self.SPEC) + 1)
        self.assertIn("git -C docs/spec rev-parse HEAD", steps[self.SAID])
        self.assertIn("$GITHUB_STEP_SUMMARY", steps[self.SAID])


class CommitsOfMain(unittest.TestCase):
    def base_after(self, *tags: str) -> str:
        """The title of the commit the job starts from, `tags` set one commit after another."""
        step = steps_of("main-commits", "quality.yml")["Validate every commit since the last release"]
        line = re.search(r"^ +(base=.+)$", step, re.M).group(1)
        with tempfile.TemporaryDirectory() as folder:

            def git(*arguments: str) -> None:
                identity = ("-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.hooksPath=/dev/null")
                subprocess.run(["git", *identity, *arguments], cwd=folder, check=True, capture_output=True)

            git("init", "-q")
            git("commit", "-q", "--allow-empty", "-m", "first")
            for tag in tags:
                git("commit", "-q", "--allow-empty", "-m", tag)
                # reviewer-infra FP: the step reads lightweight tags, by --tags — see PR #1484
                git("tag", tag)
            git("commit", "-q", "--allow-empty", "-m", "last")
            script = f'{line}\ngit log -1 --format=%s "$base"'
            result = subprocess.run(["bash", "-c", script], cwd=folder, check=True, capture_output=True, text=True)
        return result.stdout.strip()

    # #1476 — the end of a batch does not hide a commit made since the last release.
    def test_1476_the_check_of_main_starts_at_the_last_release(self):
        self.assertEqual(self.base_after("v0.1.0", "batch/2026-01-01"), "v0.1.0")

    # #1476 — with no release yet, the history is read from its first commit.
    def test_1476_with_no_release_the_check_reads_the_whole_history(self):
        self.assertEqual(self.base_after("batch/2026-01-01"), "first")


def call_of(job: str, workflow: str) -> str:
    """The lines of a job that calls a shared workflow."""
    text = (WORKFLOWS / workflow).read_text(encoding="utf-8")
    return re.search(rf"^  {job}:\n(.*?)(?=^  [\w-]+:\n|\Z)", text, re.M | re.S).group(1)


def platforms_of(call: str) -> set[str]:
    """The platforms a call of a shared workflow names in its `platforms` input."""
    named = re.search(r"^      platforms: (.+)$", call, re.M)
    return set(re.split(r"[,\s]+", named.group(1).strip())) if named else set()


class SharedCi(unittest.TestCase):
    # #1041 — a break that only Windows shows fails the pull request, not the release.
    def test_a_pull_request_builds_the_application_on_windows(self):
        built = platforms_of(call_of("quality", "quality.yml"))
        self.assertIn("windows", built)
        self.assertLessEqual(built, platforms_of(call_of("release", "release.yml")))

    # #1041 — the shared jobs skip a pull request that changes only documents: the checks
    # that read documents run in the job every pull request has.
    def test_a_pull_request_of_documents_alone_has_its_documents_checked(self):
        steps = "".join(steps_of("pr-checks", "quality.yml").values())
        for check in (
            'npx prettier --check "**/*.md" --ignore-path .gitignore',
            "python3 scripts/rule-homes.py",
        ):
            self.assertIn(check, steps)

    # tauri-ci's contract: every call to it is at one version, its commit and tag together.
    def test_every_call_to_tauri_ci_is_at_one_version(self):
        calls = [
            call
            for workflow in WORKFLOWS.glob("*.yml")
            for call in re.findall(
                r"uses: phileggel/tauri-ci/\S+?@(.+)$", workflow.read_text(), re.M
            )
        ]
        self.assertGreater(len(calls), 2)
        self.assertEqual(len({" ".join(call.split()) for call in calls}), 1, calls)
        self.assertRegex(calls[0], r"^[0-9a-f]{40}\s+# v\d+\.\d+\.\d+$")


if __name__ == "__main__":
    unittest.main()
