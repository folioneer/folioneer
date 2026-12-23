# Workflow — folioneer's additions to daneel's method and loop

This document holds only what is folioneer's own, beside daneel's method and loop
(`CLAUDE.md`); where it and the plugins disagree on what they hold, the plugins are the
rule.

## Issues and the Project

- **The Project** is github.com/orgs/folioneer/projects/1 (`plan-batch` in
  `.claude/daneel.json`). An old `TODO-NNN`, `DEBT-NNN` or `FLOW-NNN` is found by
  searching the issues for `Migrated from <id>`. A spec rule is `TRIGRAM-NNN`; the scheme
  and the registered trigrams live in `docs/spec/README.md`.
- **A roadmap stage** (MVP, Phase 2, Phase 3) is a milestone.
- **A refactor slice blocks** every issue that changes a file it moves or cuts: the issue
  names the slice as blocking (GitHub's dependency) and starts once the slice is merged,
  so a frozen file is never grown in the meantime (#1253).

## The loop here

- **Acceptance tests** (`loop.md` § 1, Acceptance): Rust for logic, Vitest for rendering, E2E
  for what a user does; the spec is `docs/spec/<feature>.md`, the contract
  `docs/contracts/<domain>-contract.md` (`docs/contracts/README.md`).
- **Self-check**: while working, the recipes take a scope (`just test <paths>`,
  `just test-rust <filter>`, `just check --frontend` or `--backend`); `just harness
--coverage` runs before the first push (`run-entry.recipes.push_harness`).
- **The branch** is named when it is created: renaming the head branch of an open pull
  request closes the pull request.
- **Evidence**: beside `/app:visual-proof`, the E2E run in CI captures the real
  application and links its screenshots from the pull request.
- **CI reviewers**: the code lanes, and `contract` on a changed contract; `guides` and
  `adr` run locally only; for `spec`, see § The spec.
- **The gold here**: logic in Rust, the frontend renders (`docs/frontend-rules.md` F32,
  guarded by A12); the backend layout (`backend-rules.md` B0, B37–B43), the frontend
  layout (`frontend-rules.md` F0, F26–F28; FE-3 holds
  the imports between features) and the error model (`error-model.md`); factories and
  aggregate-root methods (`backend-rules.md` B7, B44); one event per action on the bus.

## Design proposal

The mocks are pushed to `folioneer/folioneer-design` (owner, 2026-10-19;
`design-proposal.repo`) — one folder per issue, straight to its `main`, no pull request,
review or CI — and posted on the issue with each image inline. A new surface has no current
state to capture (owner, 2026-10-24). Once validated, the mocks are the window's
description: no spec restates them (`docs/surfaces/README.md`), and the task's pull request
adds their issue and folder under their screen in `docs/surfaces/window.md`.

## The spec

The spec lives in `folioneer/folioneer-spec`, private (owner, 2026-12-04;
`spec-proposal.repo`); `docs/spec` is a clone of it on each computer, which git ignores and
the agent never edits (a deny line in `.claude/settings.json`). A change goes through
`/app:spec-proposal` (`app`'s `README.md` § A spec in its own repository). No spec file is
in this repository, so the review's `spec` lane never fires; a workflow that reads the spec
checks it out (its step "Check the spec out at its folder"). A new computer clones it at
`docs/spec` (`gh repo clone folioneer/folioneer-spec docs/spec`); `just worktree` gives a
new worktree its own clone. A PR from a fork gets no
spec, and its Quality fails: the tests that read the spec are never skipped.

Where a rule's words may appear is the plugin's rule (`app`'s `README.md` § A spec in its
own repository; owner, 2026-12-22). The folder's earlier commits stay in this repository's
history.

## The site

folioneer.com is `folioneer/folioneer-site`; its workflow publishes the `site/` folder of its
`main` on GitHub Pages, and nothing else of it. Its tickets are filed here, on the same board:
one that changes the site alone carries the `website` label, one that also changes the
application does not (owner, 2026-12-19).
A change to it follows this repository's flow (owner, 2026-12-14, #1154): in a clone in the
session's scratchpad, a branch, a pull request naming the issue, its check `Pages` green, then
`<app>/skills/run-entry/scripts/merge.py` run in that clone, whose own `required-checks.json`
it reads. Commits there carry the GitHub account's no-reply address: GitHub merges no other.
The site describes only what a published release holds, each page in English (the root)
and in French (`fr/`). Its legal notices (the foot of each page) change only on the owner's yes.

## Ending a batch

- **The batch sweep** runs `app:spec-checker` on every spec the batch's items named in
  their Spec field or its repository changed since the last batch end: `git -C docs/spec
pull`, then `git -C docs/spec log --name-only --format= --since="$(git log -1
--format=%cI <tag>)"`, `<tag>` from `git describe --tags --abbrev=0 --match 'v*' --match
'batch/*'`.

## Releasing

A batch never cuts a release: `/app:release` does, when the owner asks. A `just
release-check` failure is fixed in a pull request of its own before the release; the `v*`
tag starts `release.yml`, which builds the draft; the owner publishes it with `just
publish-release`, which checks the draft first.

## The harness

`just harness` locally; the same set as required checks on every pull request, except
coverage and the E2E suite, which are CI's (`just harness --coverage` measures coverage
locally too). The harness runs only the layers a change touched
(`scripts/changed-scope.sh`): a docs, strings or CI change pays lint and build, never a
coverage run. CI's Quality runs every layer (phileggel/tauri-ci's shared `quality.yml`,
through the `ci-*` recipes), except on a pull request that changes only documents (`*.md`,
`docs/`): the checks that read documents run in its `pr-checks` job. The full SQLx check
(`cargo sqlx prepare --check`) runs only in CI and for a release: it makes cargo rebuild the
crate, and the local offline build already fails on a query missing from `.sqlx/`. The git
hooks run only the fast checks for the same scope; a Markdown-only change costs Prettier and
nothing else. Each run past its usage and coverage checks keeps its whole output in `tmp/harness/`, one log per run, `-failed` in
the name of a run that failed; the next run never replaces it, and the last ten are kept.

| Check                              | Where                                                                                         | Gate                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ---------------------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Lint, format, type-check           | `scripts/check.py`, Quality                                                                   | any error                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Architecture rules A7, A9, A12–A14 | `scripts/arch-check.py`, Quality                                                              | any violation; frozen debt may only shrink, or move with its code (`arch-allowlist.json`)                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Common rules                       | `Common rules` in `.github/workflows/review.yml`, every PR; `/app:run-entry` locally          | a file that breaks a rule of daneel's `size-check.py` or `arch-check.py` more often than on `main`; a changed file left with an interactive element that has no `id`. The settings are `arch-check` in `.claude/daneel.json`, read from `main`                                                                                                                                                                                                                                                                                             |
| Unit and integration               | Vitest, cargo test, Quality                                                                   | any failure                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Coverage floors                    | `scripts/coverage-gate.py`, Quality                                                           | frontend features or backend logic under its floor (`coverage-gates.json`, set by the owner: `loop.md` § 3); the backend report comes from `cargo llvm-cov` with inline test modules stripped (`scripts/coverage-strip-tests.py`)                                                                                                                                                                                                                                                                                                          |
| Golden portfolio                   | `src-tauri/tests/golden_portfolio.rs`, Quality                                                | any drift in a pinned figure (`tests/golden/expected.json`); a change that moves one names it in its issue's Done when and regenerates with `GOLDEN_UPDATE=1`                                                                                                                                                                                                                                                                                                                                                                              |
| Contracts and bindings             | `scripts/contract-check.py` + `contract-gaps.json`, cargo test, Quality                       | `src/bindings.ts` is not what the core generates (`just generate-types`); a command of it without a row in a contract, a row without a command, arguments, a return type, a struct or an enum that are not the generated ones, or a row promising an error code its command's error type cannot carry; the gaps known when the check arrived are listed and the list only shrinks. Which codes a command returns is not in the bindings: that half is read (a hand amendment per `docs/contracts/README.md`, then `app:contract-reviewer`) |
| Dependency licences                | `scripts/licence-check.py` + `licence-allowlist.json`, Quality                                | a crate reached without a dev-dependency, or an npm package not flagged dev, carries a licence outside the allow-list and is not accepted there by name under that exact licence; an exception nothing uses any more fails too                                                                                                                                                                                                                                                                                                             |
| E2E on the real app                | `quality / E2E (linux)` (`just ci-e2e`), every PR that touches more than documents            | any failure; the screens kept in the run's `e2e-output-linux` artifact                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Windows build                      | `quality / Build (windows)`, every push to `main`; a PR's branch by `gh workflow run Quality` | the application does not build on Windows as the release builds it, the installer left out                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Reviewer prompts                   | `.github/workflows/review.yml`, every PR                                                      | any 🔴 in a lane the diff touches, daneel's `lanes` and `review` actions at the release `review.yml` pins; a lane reviews a pull request once, then passes when every 🔴 and 🟡 of its report is graded; fails closed without the `CLAUDE_CODE_OAUTH_TOKEN` subscription secret                                                                                                                                                                                                                                                            |
| Commit hygiene                     | Quality `pr-checks`, and `main-commits` on a push to main (`scripts/commit-check.sh`)         | description > 100, a scope off the list, wrong type, trailer, an author other than the owner                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Merge guard                        | the plugin's `merge.py`, `required-checks.json`                                               | refuses unless every required check is green and every CI 🔴 and 🟡 graded; folds `fixup!` commits, so a task lands as one commit; record files (`run-entry.record_paths`) moving on `main` leave the checks standing                                                                                                                                                                                                                                                                                                                      |
| Security audit                     | `security-audit.yml` (phileggel/tauri-ci's), weekly; Quality, on a PR that changes a lockfile | a known advisory in `package-lock.json` (moderate and above, dev dependencies left out) or `src-tauri/Cargo.lock` not accepted in `src-tauri/.cargo/audit.toml`                                                                                                                                                                                                                                                                                                                                                                            |
| Mutation sweep                     | `.github/workflows/mutants.yml`, monthly                                                      | none; cargo-mutants on the logic code (`src-tauri/.cargo/mutants.toml`), survivors listed in the sticky issue "Mutation sweep — surviving mutants" (`scripts/mutants-report.py`: the issue names a shard that measured nothing, and the report job fails), filed as `task` issues, `mutants.out` kept 90 days                                                                                                                                                                                                                              |

The `main-protection` ruleset (a copy of the plugin's `ruleset.json`, nobody bypassing it)
requires the checks of `required-checks.json` of every update of `main`: `merge.py` and
`release.py` land through a pull request GitHub merges, and neither pushes to `main`.

**The usage log.** The audit after a batch reads `logs/usage.log`: one line per run of
a script or a recipe (time, tool, duration, result), written by `scripts/usage_log.py`;
an interrupted run's result is its signal's, `exit 130` or `exit 143`.
The file is local, never committed, capped at 5 000 lines, and emptied once its figures
are in the batch's audit. A new Python or shell script logs itself
(`usage_log.start()` first thing in its `__main__` block, `. scripts/usage-log.sh` after
its `set` line); a recipe that runs no script depends on `(_used "<recipe>")`. Nothing
is logged in CI, nor by the script tests (`USAGE_LOG=off`). A script that only CI
runs does not log. A script that runs another logs both (`harness.sh` and each check it
calls), and a worktree keeps its own file: the audit reads the main checkout's. Skills and agents are
counted from the session's transcript.

**Heavy runs.** A mutation sweep runs in CI only (`mutants.yml`): the local machine cannot carry it beside the hooks and other builds, and an in-place run that dies leaves a mutated source file behind (`git status` first, `git checkout -- <tree>` restores it). A background job is stopped by its task or process id, never by name.

**The infra lane's own checks.** What `app:reviewer-infra` checks for this project,
beside its own checks:

- `contract-gaps.json` is a harness record: an entry appearing or growing 🔴, as for
  `arch-allowlist.json`;
- `licence-allowlist.json` and `src-tauri/.cargo/audit.toml` hold the accepted exceptions: an
  entry added with no reason in the file or in the pull request's body 🔴;
- a recipe needs a caller — CI, a git hook, a skill, a script — or a line in `CLAUDE.md`
  § Commands as a tool people run 🟡; a change that removes a recipe's last caller removes
  the recipe;
- a workflow a required check comes from has a `workflow_dispatch` entry (with the pull
  request's number when it posts to one) 🟡: GitHub drops pull-request events at times, and
  `gh workflow run <name> --ref <branch>` is then the way to fire the runs;
- `prepare-sqlx` names its prerequisite, the `DATABASE_URL` it reads, in its doc comment 🟡;
- the Windows bundle: WiX artifacts (`release/wix/`) cleared before a release build 🟡, and
  an `icon.ico` over 64 KB 🟡 (WiX `light.exe` can fail without a message).

## Where the loop runs

`loop.md` § 8. Here the allow list in `.claude/settings.json` scopes the flow; it
is not a sandbox; the deny list refuses the usual spellings of the absolute rules as a
reminder, not a proof. What is enforced is the harness and the merge guard.
