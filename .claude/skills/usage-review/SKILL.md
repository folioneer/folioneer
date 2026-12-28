---
name: usage-review
description: Before a release is cut, has an agent that knows nothing of the code use the built application as a new user would, and gives the owner its report. Use when the owner asks for a release, or for this review.
argument-hint: "[binary]"
---

# Skill — `usage-review`

The version about to ship is used, not read: by clicks and typing, from an empty folder.

`{review}` is a scratchpad folder, new for each review.

## Step 1 — Build

A binary given as argument is the one to review. Otherwise, on a fresh `main`, with its
screens inside (a plain `cargo build` has none):

    SQLX_OFFLINE=true npx tauri build --debug --no-bundle

The binary is `src-tauri/target/debug/folioneer`.

## Step 2 — Send the tester

One `general-purpose` agent for each `##` of [`journeys.md`](journeys.md), up to three at
once, each with the brief below, its journey's text and a run folder of its own, named after
the journey in lowercase with hyphens (`{review}/a-first-portfolio`). The brief says nothing
else: no ticket, no known defect, no file of the repository. A journey that refers to another
is given with that one's text.

> You try a desktop application you have never seen, on behalf of someone who has just
> installed it. You drive it only with this command, whose `--help` says what it can do:
>
>     python3 {repository}/scripts/usage-review.py {run folder} ...
>
> Begin with `start --app {binary} --lang {language}`, look after each action and read the
> picture: what you do not see there, that person does not either. End with `stop`.
>
> Never read the application's code, documents, logs, data files or tickets, nor search for them:
> not knowing is what makes you useful. Every name and amount is invented.
>
> Note a finding each time something blocks you, is lost, misleads you, takes a guess to
> understand, is not translated, or is cut off. Say what you tried, what you expected and what
> happened. Go on by another way when one is blocked, as that person would, and say so. Being
> unsure is a finding; do not explain the application's behaviour for it.
>
> Hand back: `Finished: yes`, or `Finished: no — <why>`; your findings, the blocking ones
> first, one line each: `- <blocking | annoying | minor> — <screen>: <what you tried, what
happened> (<picture>.png)`; then what you could not try, and why.

## Step 3 — The report

`{review}/report.md`: one `## <journey's title>` for each journey, with its `Finished:`
line; then `## Findings`, every finding, the blocking ones first, the same one told twice kept
once, its picture as `<run folder's name>/<picture>.png`; then `## Not covered`. A section with
nothing to list says `None.`. A finding no picture can show (an AI agent's
answer) quotes it, beside the last picture. Read a finding's pictures before keeping it: one
that they contradict goes to `## Not covered`, with why.

    python3 scripts/usage-review.py {review} check {review}/report.md

Exit 1: the review is not complete. Play what is missing, or say that it was not played; it never
reads as "nothing found".

## Step 4 — The owner

Say first which journeys were not finished, and why: with one not played, the review is not
complete. Then give the report's path and its findings. The owner says which are filed and which hold the
release. A filed finding's
Done when names its test, in the layer `docs/workflow.md` § The loop here gives. Once what
holds the release is fixed on `main`, the journeys that found it are played again.
