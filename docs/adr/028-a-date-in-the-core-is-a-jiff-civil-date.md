# ADR 028 — A Date in the Core Is a jiff `civil::Date`

**Date**: 2026-12-18
**Status**: Accepted
**Origin**: owner-asked

## Context

A calendar date — a transaction's day, a lot's acquisition, a fee schedule's start, a
period's bounds — is carried two ways in the core: as a `String` (about 480 fields and
parameters, into the domain) and as chrono's `NaiveDate` (301 uses), parsed and formatted
wherever it is needed (27 parses, 77 copies of the `%Y-%m-%d` format). Two types for one
idea let an unchecked text reach the domain, and spread the parsing rules. chrono is
reported unmaintained (RUSTSEC-2026-0543, 2026-09-14). Moving every date to one type is
costly to reverse, so the type is chosen once, before the migration (#1047).

## Decision

A date in the domain and the services is jiff's `civil::Date`. It is parsed from and
formatted to its written form, ISO `YYYY-MM-DD`, in one place only; the written form
stays where a date leaves the core or enters it — the database, the commands and their
bindings, an AI agent's tools, the command line and the export.

- **jiff** (chosen): maintained, stable since 1.0 and already in the dependency tree; its
  calendar arithmetic adds months, quarters and years with an explicit end-of-month rule,
  which the fee schedules, the performance periods and the date windows of the specs
  need. Neither sqlx nor specta reads it, and none needs to while the boundaries keep the
  written form.
- **time**'s `Date`: maintained, and read by sqlx and specta; but it adds no months, so
  that arithmetic would be the project's own code to write and keep right.
- **chrono**'s `NaiveDate`: the least work, most uses being there already; but it is
  reported unmaintained, an advisory the audit would have to accept for good.

## Consequences

- **Pros**: one type, checked once at the boundary; a malformed date never reaches the
  domain; month and quarter arithmetic come from a maintained crate; chrono leaves the
  dependencies once the migration ends (#1064, #1065).
- **Cons**: every chrono use and every date `String` inside the core is rewritten; jiff
  has no sqlx or specta integration, so a boundary that one day wants a typed date writes
  its own conversion.
