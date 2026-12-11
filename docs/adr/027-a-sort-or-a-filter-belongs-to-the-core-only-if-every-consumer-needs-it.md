# ADR 027 — A Sort or a Filter Belongs to the Core Only if Every Consumer Needs It; Figures Are Always the Core's

**Date**: 2026-12-07
**Status**: Accepted
**Origin**: owner-asked

## Context

The core serves three consumers: the window, the command line and an AI agent (MCP).
Until this decision, `docs/frontend-rules.md` F32 said the window never groups, orders or
filters by business meaning, and A12 (`scripts/arch-check.py`) failed on any new `.sort(` or
`.filter(` in feature code. So a display-only need landed in the core: the specs gave the
holdings by name (ACD-033), the countries in the account form's order (ACC-040), and an
alphabetical picker (#1074) would have needed a core parameter that only the window uses. Meanwhile a figure must stay
the same on every consumer: several currencies, micro-unit rounding and figures that do not
add up, such as a return, are what the core exists to handle.

## Decision

**One test for a sort or a filter: is it useful to every consumer of the core?** (owner,
2026-12-07, on #1075).

- **Yes → a core parameter**, which every consumer calls, the window included: an
  account's transactions by type, asset or date; the accounts of a profile; archived
  accounts left out by default; the accounts a recording may go into; a ledger's
  chronological order; lots in the order a cost basis method takes them.
- **No → the surface's**, on the rows it received: an alphabetical picker, a table re-sorted
  by a clicked column, the Cash row first, holdings grouped by class, a text search over a
  page. The window does it in a hook or a presenter, the command line in its own
  formatting, an AI agent on what it reads.

**Figures are always the core's.** Every named figure — an account's total, the
portfolio's total in the reference currency, a performance, an unrealized gain — is
computed by the core. A surface filter only hides rows and never recomputes a figure; a
screen that hides rows while its figures stay those of the whole set says how many rows are
hidden next to them. A figure that must follow a filter comes from the core, so that filter
is a core parameter. No surface computes a figure, not even a subtotal of the rows shown.

**Two exceptions stay with the core, even for a display need:**

- **A deterministic default order**: every list the core returns comes in a stable order
  (for instance by name, then by identifier), so the command line's output does not shift
  between calls and an agent reading page after page neither misses nor repeats a row.
  Surfaces stay free to re-sort.
- **Paginated or large lists**: a surface can only sort or filter what it received, so on
  a paginated or long list sorting and filtering stay query parameters the core applies,
  even when one surface alone uses them.

Alternatives considered:

- **Every sort and filter in the core** (F32 as it stood) — rejected: display-only
  parameters that the command line and an agent never call, and a core change for each new
  screen.
- **Every sort and filter in the surfaces** — rejected: each surface would rebuild the
  business orders and filters (a ledger's order, archived accounts left out), and they
  would drift apart.
- **Totals or subtotals computed by the surfaces** — rejected: currencies, rounding and
  figures that do not add up would be handled in three places.

## Consequences

- **Pros**: the core's contract holds only what every consumer uses; a new screen's order
  or picker needs no core change; every consumer reads the same figures.
- **Cons**: each list's sort or filter is judged once against the test; a screen that hides
  rows must say so beside its totals; the window holds display sorts and filters again, in
  its hooks and presenters.

## Guard

- **Reversal looks like**: a core parameter only the window calls for a display order; a
  surface that adds amounts or recomputes a figure; a core list with no stated order.
- **Guard**: A7 (`scripts/arch-check.py`) refuses a `.reduce(` in feature code; A12
  refuses a sort or a filter outside a hook or a presenter; `app:reviewer-frontend` and
  `app:reviewer-arch` apply the test to a new one (`docs/frontend-rules.md` F32).
