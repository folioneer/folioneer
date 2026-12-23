"""Tests for the scoped recipes of the justfile (FLOW-014) — run with `just test-scripts`.

`just --dry-run` prints the commands a recipe would run without running them. The CI job
that runs the script tests has no `just`, so these are skipped there: `just harness` is
what runs them.
"""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def dry_run(*recipe: str) -> str:
    result = subprocess.run(
        ["just", "--dry-run", *recipe],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    return result.stdout + result.stderr


@unittest.skipUnless(shutil.which("just"), "just is not installed")
class ScopedRecipes(unittest.TestCase):
    # FLOW-014 — a part of the backend suite runs through the recipe, on two build jobs
    # unless the machine's own setting says otherwise.
    def test_the_backend_recipe_passes_its_arguments_and_caps_the_build(self):
        command = dry_run("test-rust", "--lib", "div_040")
        self.assertIn('cargo test "$@"', command)
        self.assertIn(
            'CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-${KIT_CHECK_JOBS:-2}}"', command
        )

    # FLOW-014 — a part of the frontend suite runs through the recipe.
    def test_the_frontend_recipe_passes_its_arguments(self):
        self.assertIn('npm test -- "$@"', dry_run("test", "src/features/settings"))

    # The lint recipe takes the layer to check.
    def test_the_lint_recipe_takes_a_layer(self):
        self.assertIn('scripts/check.py --fast "$@"', dry_run("check", "--frontend"))

    # An argument reaches the command whole: a space does not split it and the shell reads
    # nothing in it. `check` is the one recipe cheap enough to run for real here.
    def test_an_argument_with_a_space_or_a_shell_character_stays_one_argument(self):
        result = subprocess.run(
            ["just", "check", "--no such flag; echo SPLIT"],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(
            "unrecognized arguments: --no such flag; echo SPLIT", result.stderr
        )
        self.assertNotIn("\nSPLIT", result.stdout)

    # FLOW-011 — the hand-over runs the release's own validation through one recipe.
    def test_the_release_check_recipe_runs_the_validation_of_a_release(self):
        self.assertIn("python3 scripts/check.py --release", dry_run("release-check"))


@unittest.skipUnless(shutil.which("just"), "just is not installed")
class Worktree(unittest.TestCase):
    """The worktree recipe, run for real over an invented checkout and its spec."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.spec_origin = self.root / "spec-origin"
        self.repository(self.spec_origin, "README.md")
        self.checkout = self.root / "app"
        self.repository(self.checkout, "README.md")
        (self.checkout / "scripts").mkdir()
        for file in ("justfile", "scripts/usage_log.py"):
            shutil.copy(ROOT / file, self.checkout / file)
        (self.checkout / "node_modules").mkdir()

    def git(self, folder: Path, *arguments: str) -> str:
        return subprocess.run(
            ["git", "-C", str(folder), *arguments],
            capture_output=True,
            text=True,
            check=True,
        ).stdout.strip()

    def repository(self, folder: Path, file: str) -> None:
        folder.mkdir()
        self.git(folder, "init", "-q", "-b", "main")
        (folder / file).write_text("invented\n")
        self.git(folder, "add", ".")
        self.git(
            folder,
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "start",
        )

    def worktree(self) -> subprocess.CompletedProcess:
        return subprocess.run(
            ["just", "worktree", "chore/1-some-task"],
            cwd=self.checkout,
            capture_output=True,
            text=True,
            env={**os.environ, "USAGE_LOG": "off"},
        )

    # #1219 — the spec is there, a clone that pulls from where the checkout's own does.
    def test_the_new_worktree_has_the_spec(self):
        self.git(self.root, "clone", "-q", "spec-origin", "app/docs/spec")
        made = self.worktree()
        self.assertEqual(made.returncode, 0, made.stderr)
        spec = self.root / "app-chore-1-some-task" / "docs" / "spec"
        self.assertTrue((spec / "README.md").is_file())
        self.assertEqual(
            self.git(spec, "remote", "get-url", "origin"), str(self.spec_origin)
        )

    # #1219 — a checkout without the spec says so and makes no worktree.
    def test_a_checkout_without_the_spec_is_refused(self):
        made = self.worktree()
        self.assertNotEqual(made.returncode, 0)
        self.assertIn("docs/spec", made.stdout + made.stderr)
        self.assertFalse((self.root / "app-chore-1-some-task").exists())


if __name__ == "__main__":
    unittest.main()
