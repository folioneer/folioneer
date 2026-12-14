# Contract — Problem Report

> Domain: `problem_report` (a use case preparing what a user tells the maintainer; it reads the log and the build, never the portfolio; no aggregate of its own)
> Last updated by: `problem-report` spec (REP-010 to REP-036)

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName" }` object. The FE matches on `code`.

---

## Commands

| Command                      | Args                                        | Return          | Errors                                                                                  |
| ---------------------------- | ------------------------------------------- | --------------- | --------------------------------------------------------------------------------------- |
| `get_problem_report`         | `request: ReportRequest`                    | `ProblemReport` | _(infallible — REP-013: a log that cannot be read leaves the report without it)_        |
| `get_problem_report_message` | `request: ReportRequest`                    | `String`        | `EmptyText` (REP-012, REP-016), `TextTooLong` (REP-012)                                 |
| `send_problem_report`        | `request: ReportRequest, place: EmailPlace` | `()`            | `EmptyText` (REP-012, REP-016), `TextTooLong` (REP-012), `NotOpened` (REP-032, REP-034) |
| `open_guide`                 | `in_french: bool`                           | `()`            | `NotOpened` _(no rule — nothing on this computer opened the page)_                      |

Traceability:

- `get_problem_report` ← REP-010 (the log lines), REP-012 (read before a text is written), REP-013, REP-014 (what a line says), REP-020 to REP-022 (masked or not, as the request asks), REP-031 (the lines that fit beside the text and what happened to an update).
- `get_problem_report_message` ← REP-012, REP-033: the whole message, which the window puts on the clipboard.
- `send_problem_report` ← REP-030 to REP-036: opens the message, ready to be sent, in the place asked for. Nothing is sent by the application; `Ok` says that the computer answered it opened, not that the email shows.
- `open_guide` ← #1032 _(no rule: the validated mock)_: opens the getting-started guide of the site in the browser, in French or else in English; asked from the welcome and from the report. It is answered wherever a report is: while the demo is open, and at a start whose portfolio did not open.

The three commands of the report are answered while the demo is open (REP-011, the guard's list in `demo/guard.rs`), and at a start whose portfolio did not open (REP-017).

---

## Shared Types

```rust
struct ReportRequest {
    text: String,               // what the user wrote
    masked: bool,               // REP-022 — whether the values of the log lines are masked
    as_of: Option<String>,    // the report's `as_of` once it was read: the same lines are given again (REP-033)
    without_log: String,        // REP-013 — the sentence saying that the log is missing, in the user's language
    update_failure: Vec<String>, // REP-018 — what happened to an update, a line for each fact, in the user's language; empty when the report is not about one (REP-015). As it is given: never masked (REP-019) nor left out (REP-031)
}

struct ProblemReport {
    build: String,              // "Folioneer 0.29.0 Alpha" (UPD-030)
    system: String,             // the operating system and its version _(no rule)_
    log_lines: Vec<String>,     // the latest lines that fit in the email, wherever it opens, oldest first (REP-010, REP-031)
    has_log: bool,              // REP-013 — false when the log cannot be read or holds no line that counts
    as_of: String,            // when the log was read, RFC 3339 in UTC
    recipient: String,          // the address the report goes to _(no rule; REP-S2 shows it)_
}

// REP-036 — where the user reads their email.
enum EmailPlace {
    Gmail,                      // in the browser
    OutlookCom,                 // in the browser
    ProtonMail,                 // in the browser
    EmailProgram,               // the computer's own
}

// Serialized as `{ code: "VariantName" }`.
enum ProblemReportError {
    EmptyText,
    TextTooLong,
    NotOpened,
}
```

---

## Events

None published.

---

## Changelog

- 2026-12-14 — #1032: `open_guide`.
- 2026-12-14 — #1145 (REP-015 to REP-019, REP-031): `ReportRequest` gets `update_failure`, with which the text may be empty.
- 2026-12-13 — Added by `problem-report` (#1031): `get_problem_report`, `get_problem_report_message`, `send_problem_report`.
