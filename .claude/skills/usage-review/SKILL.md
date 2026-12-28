---
name: usage-review
description: Before a release is cut, has an agent that knows nothing of the code use the built application as a new user would, and gives the owner its report. Use when the owner asks for a release, or for this review.
argument-hint: "[binary]"
---

# Skill — `usage-review`

The version about to ship is used, not read: by clicks and typing, from an empty folder.

`{review}` is a scratchpad folder, new for each review.

## Step 0 — What this release needs

| The release                                                                     | Played                                                |
| ------------------------------------------------------------------------------- | ----------------------------------------------------- |
| A milestone (alpha, beta, MVP), or a version for testers, whatever it changes   | every journey, and the complete tour                  |
| Another one, that changes a screen, a journey or a tool of the agent connection | the journeys it touches, and the tour of what changed |
| Another one, that changes none                                                  | nothing: say so, and why; never "nothing found"       |

What changed: the `##` sections with a changed line under them in the screens' document, the
tools in the agent's, and what the titles name.

    git describe --tags --match 'v*' --abbrev=0
    git diff -U99999 <that tag> -- docs/surfaces/window.md docs/surfaces/mcp.md | grep -E '^(.## |[+-])'
    git log --format=%s <that tag>..HEAD

The journey in German is played at a milestone, or when texts changed.

## Step 1 — Build

A binary given as argument is the one to review. Otherwise, on a fresh `main`, with its
screens inside (a plain `cargo build` has none):

    SQLX_OFFLINE=true npx tauri build --debug --no-bundle

The binary is `src-tauri/target/debug/folioneer`.

## Step 2 — Send the tester

One `general-purpose` agent for each journey to play, a `##` of [`journeys.md`](journeys.md), up to three at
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
> not knowing is what makes you useful. Every name and amount is invented. Write nothing outside your run
> folder: others are at work beside you.
>
> Note a finding each time something blocks you, is lost, misleads you, takes a guess to
> understand, is not translated, or is cut off. Say what you tried, what you expected and what
> happened. Go on by another way when one is blocked, as that person would, and say so. Being
> unsure is a finding; do not explain the application's behaviour for it.
>
> Hand back: `Finished: yes`, or `Finished: no — <why>`; your findings, the blocking ones
> first, one line each: `- <blocking | annoying | minor> — <screen>: <what you tried, what
happened> (<picture>.png)`; then what you could not try, and why. Last, three
> answers, a line each: what did you see on screen and never use? Where did you hesitate, or
> click in the wrong place? What did you have to look for?

## Step 3 — The tour

After the journeys. Its names are the screens and the agent's tools; all of them, once a run
asked for `agent tools`:

    python3 scripts/usage-review.py {review} tour

Share the names out by kinship, about fifteen a tester, each tester with a run folder of its own and
the brief of Step 2, played in French. In place of a journey's text, ask the tester to use each one at least
once with invented data (record, correct, remove, import, export, back up, restore), each told in
the words of a person and not by its name, and to answer for each: done, problem, or not tried and
why. What an agent's tool recorded or asked is looked at in the window. `pick` gives the import
its file, in a debug build only; no other system dialog can be driven: what needs one is not tried.

## Step 4 — The report

`{review}/report.md`: one `## <journey's title>` for each journey, with its `Finished:`
line; then `## Findings`, every finding, the blocking ones first, the same one told twice kept
once, its picture as `<run folder's name>/<picture>.png`; then `## Leads on ergonomics`, the
testers' last three answers, five lines at most, each with its screen; `## Not covered`, with what is
particular to Windows; `## Cost`, the runs, their minutes and tokens; and, when a tour was
played, `## Tour`, one line for each name: `- <name>: done`, `problem — <what>` or `not tried — <why>`.
A section with nothing to list says `None.`. A finding no picture can show (an AI agent's
answer) quotes it, beside the last picture. Read a finding's pictures before keeping it: one
that they contradict goes to `## Not covered`, with why.

Once the findings are written, compare them with the open issues and those closed as not planned:
the new ones stay, the others become one sentence with their numbers, not a list item.

    python3 scripts/usage-review.py {review} check {review}/report.md --tour all

`--tour` takes the names, separated by commas, when only some were to be played; without a tour,
it is left out. A journey Step 0 leaves out reads `Finished: no — <why>`.

Exit 1: the review is not complete. Play what is missing, or say that it was not played.

## Step 5 — The owner

Say first what Step 0 asked for and was not played or finished, and why: the review is then not
complete. Then give the report's path and its findings. The leads are opinions:
none holds a release, and the review never says that the ergonomics were checked. The owner
says which findings are filed and which hold the release. A filed finding's Done when names its test, in the layer `docs/workflow.md` § The loop here gives. Once what
holds the release is fixed on `main`, the journeys or the part of the tour that found it are played again.
