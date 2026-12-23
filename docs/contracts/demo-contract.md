# Contract — Demo Portfolio

> Domain: `demo` (beside the contexts, as `agent_connection` — opens an invented portfolio, read-only, in place of the user's)
> Last updated by: `demo-portfolio` spec (DEM-010 to DEM-032A), `account` spec (ACC-041A), `problem-report` spec (REP-011), `update` spec (UPD-047), `management-fee-deduction` spec (FEE-035), `market-price` spec (MKT-218)

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName" }` object. The FE matches on `code`.

---

## Commands

| Command          | Args                               | Return      | Errors                                                                                                                   |
| ---------------- | ---------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------ |
| `get_demo_state` | `language: String`                 | `DemoState` | _(infallible — reads the country chosen and the switch; a country that cannot be read offers no demo: DEM-011 — logged)_ |
| `open_demo`      | `welcome_language: Option<String>` | `()`        | `NotAvailable` (DEM-011, DEM-011A), `AlreadyOpen` (DEM-019), `Unreadable` (DEM-019A)                                     |
| `leave_demo`     | —                                  | `()`        | `NotOpen` (DEM-019)                                                                                                      |

Traceability:

- `get_demo_state` ← DEM-011 (a demo exists for the portfolio's country: France's, Germany's, the United Kingdom's), DEM-011A (`language`, this computer's as a BCP 47 tag, gives the welcome's while no country was chosen), DEM-018 (available, open, its date).
- `open_demo` ← DEM-010 (the demo is made by this version, without any network), DEM-010A (its own country and currency), DEM-011 (the country's demo), DEM-011A (`welcome_language`: this computer's when the welcome asks, none from Settings), DEM-012 and DEM-014 (the user's portfolio, empty or not, is not touched), DEM-016 (every read answers from it), DEM-017 (read as of its date). Publishes `DemoOpened`.
- `leave_demo` ← DEM-013 (back to the user's portfolio, in the profile in use). Publishes `DemoLeft`. A launch never starts in the demo (DEM-015).

**While the demo is open**, every command is refused before it runs with `DemoRefusal`:
`{ code: "DemoOpen" }`, but for the reads DEM-016 answers from the demo and what acts on this
computer alone (the guard's lists, `demo/guard.rs`). Refused: what records, corrects or removes
(DEM-020), with the previews and draft checks that prepare it; a refresh or a backfill asked in
the demo (DEM-021); an export, a backup saved or
restored, with the pickers of their folder and file (DEM-022); the profile in use (DEM-023A); an AI agent's asks and
sessions, answered or ended once the demo is left (DEM-032A). Still answered: the demo's own
commands, each with its own errors (`open_demo` answers `AlreadyOpen`, DEM-019), what this build
and its start hold (`get_capabilities`, `get_supported_exchanges`, `get_startup_failure`), the
computation of a fee's period rate (`get_period_fee_rate`, FEE-035), the log (`log_frontend`), this computer's
settings — the External provider, the scheduled fetch, AI agents allowed, with the program an AI agent client starts (`get_agent_program_path`) (DEM-023,
DEM-031) —, a fetch under the `Launch` trigger, which an External provider just chosen
starts for the user's portfolio (MKT-218), the first steps, read from the user's portfolio
(`get_first_steps`, FST-021), the copies kept on this computer (`get_kept_copies`, DEM-016), the restore made at a start
(`get_restored_at_start`, `forget_restored_at_start`, UPD-047), an update that failed
(`get_failed_update`, `forget_failed_update`, UPD-047), this build's updates and its way back
(`check_for_update`, `download_update`, `install_update`, `install_last_version`, `open_download_page`, `update-contract.md`), and the problem report
(`get_problem_report`, `get_problem_report_message`, `send_problem_report`, REP-011) with the guide it leads to (`open_guide`). An AI agent's call is refused with the same code
(DEM-032).

---

## Shared Types

```rust
struct DemoState {
    available: bool,   // a demo exists for the portfolio's country (DEM-011)
    welcome_available: bool, // the welcome offers one: the country's or, none chosen, the language's (DEM-011A)
    open: bool,        // the demo is open
    date: String,      // the demo's date, YYYY-MM-DD (DEM-017)
}

// Serialized as `{ code: "VariantName" }`.
enum DemoError {
    NotAvailable,   // DEM-011, DEM-011A — no demo for the portfolio's country, or the computer's language
    AlreadyOpen,    // DEM-019
    NotOpen,        // DEM-019
    Unreadable,     // DEM-019A — the user's portfolio stays open
}

// Serialized as `{ code: "DemoOpen" }` — any refused command while the demo is open.
enum DemoRefusal {
    DemoOpen,
}
```

---

## Events

### Published

| Event        | Payload | Published by                           |
| ------------ | ------- | -------------------------------------- |
| `DemoOpened` | —       | `open_demo`, once it is open (DEM-018) |
| `DemoLeft`   | —       | `leave_demo`, once left (DEM-018)      |

### Subscribed (frontend re-fetch triggers)

| Event                     | Payload | Rule                                                                                  |
| ------------------------- | ------- | ------------------------------------------------------------------------------------- |
| `DemoOpened`              | —       | DEM-016, DEM-018 — the app store reads the demo's state and the whole portfolio again |
| `DemoLeft`                | —       | DEM-013, DEM-018 — the same, from the user's portfolio                                |
| `PortfolioCountryUpdated` | —       | DEM-011 — the app store reads again whether a demo is available (`currency`'s)        |

---

## Changelog

- 2026-12-23 — #1033 (DEM-010A, DEM-011, DEM-011A): a German and a British demo. `get_demo_state` takes the computer's `language`, `DemoState` gains `welcome_available`, and `open_demo` takes `welcome_language`.
- 2026-12-22 — #1059 (DEM-011, DEM-013, DEM-016, DEM-018, DEM-019): the demo's own commands and this build's are named among those still answered; the events say who publishes and who reads them. No signature changed.
- 2026-12-14 — #1032: `open_guide` is answered while the demo is open.
- 2026-12-14 — #656 (DEM-022): `pick_export_folder` and `pick_backup_file` are refused while the demo is open.
- 2026-12-14 — #1144 (UPD-047): `get_failed_update` and `forget_failed_update` are still answered in the demo.
- 2026-12-14 — #1125 (UPD-047): `get_restored_at_start` and `forget_restored_at_start` are still answered in the demo.
- 2026-12-13 — #1031 (REP-011): the three commands of the problem report are answered while the demo is open.
- 2026-12-13 — #508 (DEM-016, DEM-022): `get_kept_copies` is answered while the demo is open; `save_backup`, `compare_restore` and `restore_portfolio` are refused.
- 2026-12-12 — #1080: the settings still answered no longer name sync. No signature changed.
- 2026-12-06 — #1030 (FST-021): `get_first_steps` is still answered while the demo is open, from the user's portfolio.
- 2026-12-06 — #505 (ACC-041A, DEM-011): `get_demo_state` and `open_demo` read the portfolio's country; one that cannot be read offers no demo.
- 2026-12-06 — Added by `demo-portfolio` (#506): `get_demo_state`, `open_demo`, `leave_demo`; `DemoRefusal` for any command refused while the demo is open; events `DemoOpened`, `DemoLeft`.
