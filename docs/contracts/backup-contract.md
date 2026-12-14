# Contract — Backup

> Domain: `backup` (a use case over the whole portfolio and the copies kept on this computer; no aggregate of its own)
> Last updated by: `backup` spec (BAK-010 to BAK-033), `update` spec (UPD-040, UPD-041, UPD-047)

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName" }` object. The FE matches on `code`. Whatever a restore is refused for, the portfolio in place is untouched.

---

## Commands

| Command                    | Args                    | Return                    | Errors                                                                                                                                                                                                                                              |
| -------------------------- | ----------------------- | ------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pick_backup_file`         | `kind: String`          | `Option<String>`          | _(infallible — `None` when the user closes the picker, or when what was picked has no path: logged)_                                                                                                                                                |
| `save_backup`              | `folder: String`        | `BackupReport`            | `FolderUnavailable` (BAK-013), `WriteFailed` (BAK-013)                                                                                                                                                                                              |
| `get_kept_copies`          | —                       | `Vec<KeptCopy>`           | `DatabaseError` _(no rule — the folder of the copies cannot be listed)_                                                                                                                                                                             |
| `compare_restore`          | `source: RestoreSource` | `RestoreComparison`       | `Unreadable` (BAK-022), `NewerVersion { version }` (BAK-022), `CopyGone` (BAK-021), `NotPutAside` (BAK-023, no room to read it apart), `DatabaseError` _(no rule — the copies cannot be listed, or the portfolio in place cannot be read)_          |
| `restore_portfolio`        | `source: RestoreSource` | `RestoreReport`           | `Unreadable` (BAK-022), `NewerVersion { version }` (BAK-022), `CopyGone` (BAK-021), `NotPutAside` (BAK-023), `NotReplaced` (BAK-024), `DatabaseError` _(the copies, as above)_                                                                      |
| `get_offered_copy`         | —                       | `Option<OfferedCopy>`     | `DatabaseError` _(no rule — the copies cannot be listed or read apart)_                                                                                                                                                                             |
| `read_restore_at_start`    | `source: RestoreSource` | `BackupSummary`           | `Unreadable` (BAK-022), `NewerVersion { version }` (BAK-022), `CopyGone` (BAK-021), `NotPutAside` (BAK-023, no room to read it apart), `DatabaseError` _(no rule — the copies cannot be listed)_                                                    |
| `restore_at_start`         | `source: RestoreSource` | `()`                      | `Unreadable` (BAK-022), `NewerVersion { version }` (BAK-022), `CopyGone` (BAK-021), `NotPutAside` (BAK-023), `NotReplaced` (BAK-024, another program having the portfolio open included), `DatabaseError` _(no rule — the copies cannot be listed)_ |
| `get_restored_at_start`    | —                       | `Option<RestoredAtStart>` | _(infallible — `None` when there is none to tell, or it cannot be read)_                                                                                                                                                                            |
| `forget_restored_at_start` | —                       | `void`                    | _(infallible — a failure is logged)_                                                                                                                                                                                                                |

Traceability:

- `pick_backup_file` ← BAK-020, BAK-029: the file to restore.
- `save_backup` ← BAK-010, BAK-011 (what is in it), BAK-012 (its name), BAK-013 (complete or nothing). The portfolio then counts as saved (FST-014).
- `get_kept_copies` ← BAK-030: the portfolios put aside, then the copies made before an update, each latest first. Answered while the demo is open (DEM-016).
- `compare_restore` ← BAK-020 (both summaries, nothing changed), BAK-025 (an older version's data brought up to date apart), BAK-027 (the AI agents connected).
- `restore_portfolio` ← BAK-021 to BAK-028, BAK-031, BAK-032. Publishes `PortfolioRestored`.
- `get_offered_copy`, `read_restore_at_start`, `restore_at_start` ← UPD-040, UPD-041, BAK-029, BAK-033. Answered only while the start is refused for a portfolio too recent (UPD-040): at any other time the call itself is rejected, without a code. `restore_at_start` restarts the application, so only a refusal is answered.
- `get_restored_at_start`, `forget_restored_at_start` ← UPD-047: the restore of such a start, until the restarted application has told it. Answered while the demo is open.

The folder and the file are chosen in the system's picker, opened by `pick_export_folder` (`data-export-contract.md`) and `pick_backup_file` (`kind`: how the picker names a backup file, in the window's language); closing it calls nothing more. Only the last path picked is taken: another folder is `FolderUnavailable`, another file `Unreadable`. Both pickers open at a refused start too. Picking, saving, comparing and restoring are refused while the demo is open (DEM-022, `demo-contract.md`).

---

## Shared Types

`NewerVersion { version: Option<String> }`: None when the portfolio did not keep the version that wrote it.

```rust
struct BackupReport {
    written_to: String,   // the full path of the file written (BAK-013)
}

struct BackupSummary {
    app_version: Option<String>,          // the version that last opened it; None when not known
    accounts: u32,                        // over every profile
    transactions: u32,
    latest_transaction: Option<String>,   // YYYY-MM-DD; None when there is no transaction
}

struct RestoreComparison {
    in_place: BackupSummary,
    restored: BackupSummary,
    puts_aside: bool,                 // BAK-023 — false when the portfolio in place holds no account and no asset
    connected_agents: Vec<String>,    // BAK-027 — by the name each gave
}

// Tagged by `kind` (BAK-021).
enum RestoreSource {
    File { path: String },
    KeptCopy { id: String },   // a `KeptCopy.id`
}

struct RestoreReport {
    put_aside: bool,   // BAK-023
}

enum KeptCopyOrigin {
    BeforeUpdate,   // UPD-032
    PutAside,       // BAK-023
}

struct KeptCopy {
    id: String,                    // names it in `RestoreSource::KeptCopy`
    origin: KeptCopyOrigin,
    app_version: Option<String>,   // the version that last opened the portfolio copied; None when not known
    made_at: String,               // RFC 3339
}

struct OfferedCopy {        // UPD-041
    copy: KeptCopy,
    holds: BackupSummary,
}

struct RestoredAtStart {            // UPD-047
    copied_at: Option<String>,      // RFC 3339; None for a backup file
    left_by: Option<String>,        // the version that left the portfolio restored; None when not known
    version_left: Option<String>,   // the version that had changed the portfolio; None when not known
    version_reached: String,        // the version that restored it
}
```

---

## Events

| Event               | Payload | Published when                                                                                                                          |
| ------------------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `PortfolioRestored` | —       | `restore_portfolio` replaced the portfolio: every read answers from the restored one, and the window reads all it shows again (BAK-026) |

---

## Changelog

- 2026-12-14 — #656: `pick_backup_file`; `save_backup`, `compare_restore`, `restore_portfolio`, `read_restore_at_start` and `restore_at_start` take only the last path picked.
- 2026-12-14 — #1125 (UPD-041, UPD-047, BAK-029, BAK-033): `get_offered_copy`, `read_restore_at_start`, `restore_at_start`, `get_restored_at_start`, `forget_restored_at_start`.
- 2026-12-13 — Added by `backup` (#508): `save_backup`, `get_kept_copies`, `compare_restore`, `restore_portfolio`; the event `PortfolioRestored`.
