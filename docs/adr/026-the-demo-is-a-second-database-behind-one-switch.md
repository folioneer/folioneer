# ADR 026 — The Demo Is a Second Database Behind One Switch

**Date**: 2026-12-06
**Status**: Accepted

## Context

The demo (DEM) opens an invented portfolio in the window, read-only, in place of the user's,
and leaves it again: every read answers from the demo (DEM-016), nothing is recorded in it
(DEM-020), and the user's portfolio goes on meanwhile — its sync, its fetches, an action
already under way (DEM-019B, DEM-031). The window's 150 commands each read a service the
application built once over the user's database. Something must decide, for every command,
which portfolio it reads, and refuse what would write.

## Decision

**The demo is a second database, made by this version and opened read-only, in the same
process; one switch holds the portfolio in use, and each command reads it once, when it
starts** (owner, 2026-12-06, on #506). The demo's database is recorded through the core's own
services into the system's temporary folder, then reopened read-only, so it always has this
version's form. While it is open, the window's reads run on services built over it, as of
the demo's date; every other command is refused before it runs, by one list of what may
still be called; an AI agent's call is refused. Background work never reads the switch, so
it stays on the user's portfolio. Where this lives is in `ARCHITECTURE.md`.

Alternatives considered:

- **A second process or a restart on the demo's database** — rejected: leaving the demo
  would restart the window, and the user's sync and fetches would stop while it is open.
- **A demo profile in the user's database** — rejected: the demo would mix with the user's
  data, sync with it and be written by the same commands (DEM-012, DEM-030).
- **A flag checked inside each service** — rejected: every write path would need the check,
  and one forgotten would write in the demo; refusing at the command's door covers them all.

## Consequences

- **Pros**: the user's portfolio, its services and its background work are untouched; a
  write cannot reach the demo, its database being read-only and the command refused first;
  the demo always matches the version that opens it.
- **Cons**: a new read command of the window must go through the switch and join the list
  of what runs in the demo, or it reads the user's portfolio, or is refused, while the demo
  is open; the demo is recorded at each opening, a second or so.

## Guard

- **Reversal looks like**: a read command of the window that reads its service without the
  switch, a service that asks whether the demo is open, or a background task that reads the
  switch.
- **Guard**: tests `dem_016_dem_017_a_read_answers_from_the_demo_at_its_date`,
  `dem_020_the_demo_database_takes_no_write`
  (`use_cases/demo_portfolio/orchestrator.rs`), the guard's tests
  (`use_cases/demo_portfolio/guard.rs`) and
  `dem_032_e1_a_call_is_refused_while_the_demo_is_open`
  (`agent_connection/end_to_end_tests.rs`).
