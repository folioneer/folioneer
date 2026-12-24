# Contract — Data Export

> Domain: `data_export` (use case — reads `account` accounts and transactions, `asset` assets and prices)
> Last updated by: `data-export` spec, `share-exchange` spec, `fraction` spec, `account-fee` spec, `backup` spec

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName" }` object. The FE matches on `code`. Infrastructure failures surface as `{ code: "DatabaseError" }` (no payload; diagnostic chain preserved server-side via `tracing::error!`).

---

## Commands

| Command              | Args                                   | Return           | Errors                                                                                               |
| -------------------- | -------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------- |
| `pick_export_folder` | —                                      | `Option<String>` | _(infallible — `None` when the user closes the picker, or when what was picked has no path: logged)_ |
| `export_portfolio`   | `format: ExportFormat, folder: String` | `ExportReport`   | `FolderUnavailable` (EXP-015), `WriteFailed` (EXP-015), `DatabaseError`                              |

Traceability: `pick_export_folder` ← EXP-010, BAK-012 (the folder of an export or a backup); `export_portfolio` ← EXP-010 (the format and the chosen folder), EXP-011 to EXP-014 (what is written, under which name), EXP-015 (complete or nothing: `FolderUnavailable` for a folder that is not there or not a folder, `WriteFailed` for one that cannot be written, nothing left behind), EXP-016 (the report), EXP-020 to EXP-025 and EXP-030 to EXP-033 (the format), EXP-050 (the per-account files and the mapper read back through the account import), EXP-051 (the mapper written beside the CSV tables).

The folder is chosen in the system's picker `pick_export_folder` opens; closing it calls nothing more (the window's mock on #509). Only the last folder picked is written into: another is `FolderUnavailable`.

---

## Shared Types

```rust
enum ExportFormat {
    Csv,    // a folder of CSV files (EXP-011)
    Json,   // one JSON file (EXP-012)
}

struct ExportReport {
    written_to: String,   // the full path of the folder or file written (EXP-016)
    accounts: u32,        // how many accounts it holds
    assets: u32,          // how many assets it holds
    transactions: u32,    // how many transactions it holds
    prices: u32,          // how many prices it holds
}
```

---

## Changelog

- 2026-12-24 — #1391 (EXP-031, EXP-032): the export's format version 9: an opening balance's `exchange_rate`, empty between two currencies when none was recorded. No command changed.
- 2026-12-14 — #656: `pick_export_folder`; `export_portfolio` takes only the last folder picked.
- 2026-12-23 — #1331 (EXP-050, EXP-051): the mapper maps the `AccountFee` type to an Account Fee. No command changed.
- 2026-12-20 — #1226 (EXP-024, EXP-031, EXP-032, EXP-051): the export's format version 8: the `AccountFee` type, which the mapper leaves not imported. No command changed.
- 2026-12-20 — #1223 (EXP-020, EXP-031, EXP-032): the export's format version 7: the accounts table gains `archived`. No command changed.
- 2026-11-29 — #525 (FRA-051, EXP-020, EXP-031, EXP-032, EXP-051): the export's format version 6: the `Fraction` type, the transactions table gains `operation_group_id`, the mapper leaves the type not imported. No command changed.
- 2026-11-29 — #524 (SHX-053, EXP-026, EXP-031, EXP-032): the export's format version 5: the transactions table gains `spin_off_percentage`. No command changed.
- 2026-11-28 — #960 (SHX-050, EXP-020, EXP-022, EXP-026, EXP-031, EXP-032, EXP-051): the export's format version 4: the transactions table gains `share_exchange_id` and `value_received` and a share exchange's three types, its given side's lots are in `lots`, and the mapper leaves the three types not imported. No command changed.
- 2026-11-07 — #509 (EXP): `export_portfolio` with `ExportFormat` and `ExportReport`; errors `FolderUnavailable`, `WriteFailed`, `DatabaseError`.
