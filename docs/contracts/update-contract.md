# Contract — Update

> Domain: `update` (use case — `update_checker`)
> Last updated by: `update` spec, `problem-report` spec (REP-018)

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName" }` object. The FE matches on `code`. Per-command reachable codes are listed in the "Errors" column of the table below. This use case has no repository: a technical failure surfaces as `{ code: "OperationFailed" }` (no payload; the cause is logged server-side via `tracing::error!`).
>
> Rust-internal type organization (per-BC enums, use-case composites, serde tagging) is out of scope for this contract — it documents the BE↔FE frontier, not Rust internals.

---

## Commands

| Command                | Args              | Return                 | Errors                                                                                                                                                                                                                                                                                                                                                             |
| ---------------------- | ----------------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `check_for_update`     | —                 | `Option<UpdateInfo>`   | `AccessRefused` _(UPD-028 — the update server refuses this build's access; also emitted as `update:error`)_, `OperationFailed` _(any other failure: updater initialisation, network, server — UPD-036; the startup check's silence is the window's, UPD-021)_. A version left on this computer is not found (UPD-043)                                              |
| `download_update`      | —                 | `()`                   | _(none — returns immediately (UPD-006, UPD-007); failures are emitted as `update:error` with `OperationFailed` (UPD-023) or `AccessRefused` (UPD-028); re-invoke to retry per UPD-024; concurrent calls silently ignored per UPD-010)_                                                                                                                             |
| `install_update`       | —                 | `()`                   | `NoDownloadedUpdate` _(precondition guard — UPD-013A: install requires a completed download)_, `AccessRefused` _(the re-check is refused — UPD-013C, UPD-028)_, `OperationFailed` _(updater initialisation, the server offers neither the downloaded version nor a newer one, or cannot be asked, or the installation itself fails — UPD-013A)_                    |
| `get_startup_failure`  | —                 | `Option<StartFailure>` | _(infallible — reads what is kept in memory; `None` while no failure is kept: the portfolio opened, or is still opening and `db:migration_error` brings it; UPD-018A)_                                                                                                                                                                                             |
| `install_last_version` | `automatic: bool` | `()`                   | `VersionUnknown` _(UPD-046 — the portfolio does not say which version last opened it, or this start was not refused for it)_, `NotPublished` _(UPD-046 — no longer published, and its installer is not kept)_, `CannotReplaceItself` _(UPD-046 — installed from a package of the system)_, `DownloadFailed` _(UPD-046, UPD-009)_, `InstallationFailed` _(UPD-046)_ |
| `open_download_page`   | `in_french: bool` | `()`                   | `OperationFailed` _(no rule — nothing on this computer opened the page)_                                                                                                                                                                                                                                                                                           |
| `get_failed_update`    | —                 | `Option<FailedUpdate>` | _(infallible — `None` when there is none to tell, or it cannot be read)_                                                                                                                                                                                                                                                                                           |
| `forget_failed_update` | —                 | `void`                 | _(infallible — a failure is logged)_                                                                                                                                                                                                                                                                                                                               |

Traceability:

- `download_update` ← UPD-044: the installer of the version in use is kept, downloaded when it is not there, before `update:complete`; one that cannot be kept gives no error.
- `open_download_page` ← UPD-046 (UPD-S20): where a version that cannot be installed is downloaded by hand.
- `install_last_version` ← UPD-042, UPD-045, UPD-049: the version that last opened the portfolio this start was refused for (`TooRecent`, `PutBack`) takes the place of the running one, from the installer kept (UPD-044) or as it was published. The application then restarts, so only a refusal is answered. `automatic` is the return of UPD-045: called again in the same launch, it answers as the first time and tries nothing.
- `get_failed_update`, `forget_failed_update` ← UPD-047: the failed update, until the version used before has told it. Answered while the demo is open.

---

## Shared Types

```rust
struct UpdateInfo {
    version: String,  // semantic version of available update (e.g. "1.2.3")
}

enum UpdateError {        // serialized as { code: "..." }
    NoDownloadedUpdate,   // install asked before a completed download
    OperationFailed,      // technical failure; cause logged server-side
    AccessRefused,        // the update server refuses this build's access (UPD-028)
}

// Serialized as { code: "..." } (UPD-046). Only the last two can be tried again.
enum VersionInstallError {
    VersionUnknown,
    NotPublished,
    CannotReplaceItself,
    DownloadFailed,
    InstallationFailed,
}

// UPD-047: an update that failed
struct FailedUpdate {
    from: Option<String>,  // the one used before; None when not known
    version: String,       // the one it was going to
    step: UpdateStep,      // the step that failed: always `Migration`
    error: String,         // the kind of the error: a name, never a sentence nor a detail
    put_back: bool,        // whether the portfolio was put back (UPD-034)
}

// REP-018: the steps of a start
enum UpdateStep {
    Copy,       // the copy made before the migrations (UPD-038)
    Migration,  // UPD-034
    Opening,    // the portfolio itself (UPD-048)
}

// Tagged by `kind` (UPD-018).
enum StartFailure {
    // UPD-040: a newer version changed the form of the portfolio's data
    TooRecent {
        running: String,          // the version running
        version: Option<String>,  // the one that last opened the portfolio; None when not known
    },
    // UPD-034: a migration failed and the portfolio was put back
    PutBack {
        running: String,          // the version running, which could not update it
        version: Option<String>,  // the one that last opened the portfolio; None when not known
        error: String,            // its kind: a name, never a sentence nor a detail (REP-018)
        detail: String,           // the error, as the log has it
        backups_dir: String,      // the copies' folder
    },
    // UPD-048, UPD-038: any other reason
    NotOpened {
        running: String,          // the version running
        version: Option<String>,  // the one that last opened the portfolio; None when not known: for `Opening`, it is known only once the migrations ran
        step: UpdateStep,         // the step that failed; `Migration`: the portfolio could not be put back (UPD-034)
        error: String,            // its kind: a name or a code, never a sentence (REP-018)
        detail: String,           // the error, as the log has it
    },
}
```

---

## Events

| Event                | Payload                | Rule                                                                                                                    |
| -------------------- | ---------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `update:available`   | `UpdateInfo`           | UPD-001, UPD-025                                                                                                        |
| `update:progress`    | `u64` — percent, 0–100 | UPD-008                                                                                                                 |
| `update:complete`    | —                      | UPD-011                                                                                                                 |
| `update:error`       | `UpdateError`          | UPD-009, UPD-023, UPD-028                                                                                               |
| `db:migration_error` | `StartFailure`         | UPD-018, UPD-018A, UPD-034, UPD-038, UPD-040, UPD-048 — sent once, during startup; `get_startup_failure` reads it again |
| `version:progress`   | `u64` — percent, 0–100 | UPD-042, UPD-045 — the download of `install_last_version`; none when the installer is kept                              |

---

## Changelog

- 2026-12-14 — #1145 (REP-018): `FailedUpdate` gets `from` and `put_back`; `StartFailure::PutBack` gets `error`, `NotOpened` gets `running`, `version`, `step` and `error`; `UpdateStep` gets `Copy` and `Opening`.
- 2026-12-14 — #1144 (UPD-042 to UPD-047, UPD-049): new `install_last_version`, `open_download_page`, `get_failed_update`, `forget_failed_update` and `version:progress`; `StartFailure::PutBack` names the version running and the one that last opened the portfolio; `check_for_update` finds no version that could not update the portfolio.
- 2026-12-14 — #1125 (UPD-040, UPD-043, UPD-048): `StartFailure`, tagged by `kind`, replaces `MigrationFailure` in `get_startup_failure` and `db:migration_error`; `check_for_update` finds no version that was left on this computer. The commands of a start on a portfolio too recent are in `backup-contract.md`.
- 2026-12-13 — #894 (UPD-013A, UPD-013B): `install_update` installs the version that was downloaded, also when a newer one is offered by then; it returns `OperationFailed` when only an older one is.
- 2026-11-21 — #873 (UPD-036, UPD-028): `check_for_update` returns `OperationFailed` for a failure that is not a refusal, instead of `None`; `install_update` returns `AccessRefused` when its re-check is refused.
- 2026-11-21 — #732 (UPD-018A): new `get_startup_failure -> Option<MigrationFailure>`; the `db:migration_error` event and `MigrationFailure` are listed.
