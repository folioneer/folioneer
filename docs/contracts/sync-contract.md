# Contract — Sync

> Domain: `sync`
> Last updated by: `multi-device-sync` + `sync-conflict-resolution` specs — `financial-asset-transaction` (TRX-024B), `cost-basis` (CBM-010, CBM-012A/B, CBM-033), `profile` (PFL-060), `account` (ACC-050), `cost-basis` (CBM-024), `fx-rate` (FXR-103), `share-exchange` (SHX-051, SHX-053), `fraction` (FRA-051)

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName", ...payload }` object. The FE matches on `code`. Per-command reachable codes are listed in the "Errors" column. Infrastructure failures surface as `{ code: "DatabaseError" }` (no payload; diagnostic chain preserved server-side via `tracing::error!`), consistent with the other contracts. Precondition guards not stated as rejections in the spec are marked _(precondition guard — inferred)_.
>
> **Runs return a report, never throw for the folder's state.** A sync run that is update-gated (SYN-035), finds the folder unavailable (SYN-069), or detects a reset (SYN-084) is a partial success — it still recorded and, where possible, published — so `sync_now` / `resume_sync` return a `SyncReportView` whose `failures` carry the condition (SYN-062: "the application reports no error for this condition"). Errors are reserved for calls that cannot start or cannot complete their own action.
>
> **What is not a command.** Recording changes (SYN-020), the change log's ordering and identity (SYN-021..027), publishing and applying (SYN-030..033, 036, 037, 060, 065, 067), encryption (SYN-050..052, 055), the headless scheduled run's publish step (SYN-068), the joiner's observation replacement (SYN-083), and every merge outcome (CFR-010..060) are backend-internal: they run inside existing writes, inside `sync_now` / automatic syncs, or inside the scheduled-fetch binary path. They have no command of their own. Four of them surface through `SyncStatusView` — unreadable files (SYN-034), the format gate (SYN-035), inconsistent holdings (SYN-040), held-back changes (SYN-041). Every other backend-scoped SYN rule is an internal mechanism with no interface. All merge outcomes are decided by the single backend resolution component (ADR-019); the frontend only reads `SyncStatusView`.
>
> **Passphrase confirmation** ("entered twice", SYN-011) is a frontend check; the backend receives one passphrase. Destructive confirmations (SYN-071) are frontend dialogs; the backend trusts the call.
>
> **Launch ordering (SYN-060).** The launch sync runs in the backend _inside_ `apply_due_fee_deductions` (account contract), before any generation, when sync is enabled and not paused — the frontend keeps calling that one command on startup; the launch run's completion reaches it through `SyncCompleted` when the run applied changes or changed the device state (see Events) — a bare marker after which it re-reads `get_sync_status` — never through that command's return value.
>
> **One condition, two wire shapes.** `UpdateRequired` and `FolderUnavailable` exist both as error codes (on calls that cannot start) and as `SyncFailure` variants (on runs that completed partially). They describe the same user-facing condition; the frontend presenter maps both shapes to one message.
>
> **Wire conventions**: identifiers and logical timestamps are strings; instants are ISO-8601 strings; the folder is an absolute path string; money is `i64`, on the scale of TRX-024 (ADR-001); a quantity is decimal text (TRX-024B).

---

## Commands

### Setup and membership

> `inspect_sync_folder` is the pre-flight read behind the two-step enable modal (SYN-011, SYN-014, SYN-019): it tells the frontend whether the folder is usable, whether it already holds a portfolio (join wording, passphrase once) or not (first device, passphrase twice), whether this installation may join, and whether the portfolio's format is readable. It changes nothing.

| Command               | Args                                                      | Return            | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------- | --------------------------------------------------------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `inspect_sync_folder` | `folder: String`                                          | `SyncFolderState` | `DatabaseError` (SYN-011/014/019 — never rejects: every condition is reported in the returned state)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `enable_sync`         | `folder: String, passphrase: String, device_name: String` | `SyncStatusView`  | `AlreadyEnabled` _(precondition guard — inferred from SYN-010)_, `PassphraseTooShort { minimum: u32 }` (SYN-012), `DeviceNameBlank` (SYN-018), `FolderUnavailable { problem: FolderProblem }` (SYN-019/069), `UpdateRequired { data_format_version: u32 }` (SYN-019/035), `PortfolioCreatedElsewhere` (SYN-081), `InstallationHoldsUserData` (SYN-014), `HeaderRejected` (SYN-051 — the folder header's key-derivation parameters are outside the range this build derives with; the header is never derived against), `PassphraseMismatch` (SYN-015/055), `HistoryIncomplete` (SYN-036 — also raised when a segment of the replay set is unreadable: a join never skips, SYN-034 applies to steady-state syncs only), `PublishFailed { problem: FolderProblem }` (SYN-013 — rolled back), `RebuildInterrupted` (SYN-080 — rolled back), `DatabaseError` |
| `start_sync_over`     | `folder: String, passphrase: String, device_name: String` | `SyncStatusView`  | `PassphraseTooShort { minimum: u32 }` (SYN-012), `DeviceNameBlank` (SYN-018), `FolderUnavailable { problem: FolderProblem }` (SYN-069), `UpdateRequired { data_format_version: u32 }` (SYN-071/035 — the folder was written by a newer version, or its header gives no format this version reads, answered with version 0: nothing of it is removed), `PortfolioCreatedElsewhere` (SYN-081 — a header came back into the folder between its clearing and the publication), `PublishFailed { problem: FolderProblem }` (SYN-013/071 — covers a failure while clearing as well as while publishing; starting over again finishes an interrupted clearing), `DatabaseError` _(callable whether or not sync is currently enabled on this device, SYN-071; an enabled device is re-enrolled as the new origin)_                                               |
| `leave_sync`          | —                                                         | `()`              | `SyncDisabled` _(precondition guard — inferred from SYN-010)_, `FolderUnavailable { problem: FolderProblem }` (SYN-082/069), `PublishFailed { problem: FolderProblem }` (SYN-082 — unpublished work is never abandoned: the device stays enabled), `DatabaseError` _(from a device that has detected a reset — `SyncStatusView.failures` contains `PortfolioReset` — leaving skips the publish step entirely, SYN-084: nothing is ever written under the old key)_                                                                                                                                                                                                                                                                                                                                                                                       |

### Running

| Command           | Args | Return           | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ----------------- | ---- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `sync_now`        | —    | `SyncReportView` | `SyncDisabled` _(precondition guard — inferred from SYN-010)_, `SyncPaused` (SYN-070), `DatabaseError` _(SYN-061; unreadable files, the format gate, an unavailable folder, and a reset are reported in `SyncReportView.failures`, not thrown — SYN-034/035/069/084)_                                                                                                                                                                                                    |
| `pause_sync`      | —    | `SyncStatusView` | `SyncDisabled` _(precondition guard — inferred from SYN-010)_, `AlreadyPaused` _(precondition guard — inferred from SYN-070)_, `DatabaseError`                                                                                                                                                                                                                                                                                                                           |
| `resume_sync`     | —    | `SyncReportView` | `SyncDisabled` _(precondition guard — inferred from SYN-010)_, `NotPaused` _(precondition guard — inferred from SYN-073)_, `FolderUnavailable { problem: FolderProblem }` (SYN-073/069 — the device stays paused), `PublishFailed { problem: FolderProblem }` (SYN-073 — the device stays paused), `DatabaseError` _(once the paused changes are published the run continues as `sync_now`: the format gate and a reset land in `SyncReportView.failures`, SYN-035/084)_ |
| `get_sync_status` | —    | `SyncStatusView` | `DatabaseError` (SYN-063 — when sync is disabled, `enabled = false`, the `Option` fields are `None`, the collections are empty, and `app_version` is still stated)                                                                                                                                                                                                                                                                                                       |

### Managing this device

| Command                   | Args                  | Return           | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------------------- | --------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `rename_sync_device`      | `device_name: String` | `SyncStatusView` | `SyncDisabled` _(precondition guard — inferred from SYN-010)_, `DeviceNameBlank` (SYN-018/072), `DatabaseError` _(the manifest is republished at the next sync; an unavailable folder does not fail the rename — SYN-069)_                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `change_sync_folder`      | `folder: String`      | `SyncStatusView` | `SyncDisabled` _(precondition guard — inferred from SYN-010)_, `FolderUnavailable { problem: FolderProblem }` (SYN-074/069), `FolderHoldsOtherPortfolio` (SYN-074 — passphrase check does not match the kept key and the folder is not empty), `InstallationHoldsUserData` (SYN-074/014 — the folder holds the portfolio as another device moved it there: joined only from a fresh installation), `UpdateRequired { data_format_version: u32 }` (SYN-035 — the same portfolio republished in a newer format), `HeaderRejected` (SYN-051 — empty-folder path, for a device that keeps no derivation parameters and reads them from the folder it leaves: that folder's header carries parameters outside this build's bounds, so they are never republished), `PortfolioCreatedElsewhere` (SYN-081 — empty-folder path: a portfolio appeared in the folder before this one was published), `PublishFailed { problem: FolderProblem }` (SYN-013 — empty-folder path), `DatabaseError` |
| `dismiss_conflict_notice` | `notice_id: String`   | `()`             | `SyncDisabled` _(precondition guard — inferred from SYN-010)_, `NoticeNotFound { notice_id: String }` (SYN-066), `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |

---

## Shared Types

```rust
// Pre-flight read of a candidate folder (SYN-011/014/019). Never rejects.
struct SyncFolderState {
    problem: Option<FolderProblem>,         // None when the folder exists and is writable; the problem otherwise
    holds_portfolio: bool,                  // a folder header is present
    data_format_version: Option<u32>,       // the format the folder's header states (SYN-035); None without a portfolio, and when the header states no format
    format_readable: bool,                  // false → the portfolio is newer than this build, or its header states no format: starting over answers UpdateRequired, and so does joining a newer one
    installation_holds_user_data: bool,     // true → joining would raise InstallationHoldsUserData (SYN-014)
}

// Why a folder cannot be used (SYN-019/069). Structured so the frontend can translate it.
enum FolderProblem {
    Missing,
    NotADirectory,
    PermissionDenied,
    Unmounted,
    OutOfSpace,
    IoFailure,          // catch-all alongside the named causes: a mid-write failure, a failed whole-file rename (SYN-032), or an encryption failure during publish
}

// What the Settings section and the shell indicator read (SYN-063): the status and its health.
struct SyncStatusView {
    enabled: bool,
    paused: bool,
    device_id: Option<String>,                       // None while disabled
    device_name: Option<String>,                     // None while disabled
    folder: Option<String>,                          // None while disabled
    app_version: String,                             // the application running on this device (SYN-063); stated whether or not sync is enabled
    last_sync_completed_at: Option<String>,          // end of the last run without a failure (SYN-063); kept across restarts; None when never synced
    roster: Vec<RosterEntry>,                        // every other device (SYN-037)
    held_back_count: u32,                            // SYN-041
    oldest_held_back_since: Option<String>,          // None when held_back_count == 0
    notices: Vec<ConflictNotice>,                    // undismissed only (SYN-066)
    inconsistent_holdings: Vec<InconsistentHolding>, // derived on read from the account BC's replayed ledger (CFR-042 / SYN-040) — a cross-BC read, like account_details
    failures: Vec<SyncFailure>,                      // empty when the last run was healthy; several may hold at once (SYN-034 + SYN-035, SYN-034 + SYN-069)
    health: SyncHealth,                     // SYN-063 — computed from the fields above when the status leaves the core
}

// SYN-063 — whether sync needs a look: paused first; needs_attention when the status carries a failure,
// a held-back change, a notice or an inconsistent holding; up_to_date otherwise.
enum SyncHealth { Paused, NeedsAttention, UpToDate }  // written "paused" | "needs_attention" | "up_to_date"

struct RosterEntry {
    device_id: String,
    device_name: String,
    data_format_version: u32,
    app_version: Option<String>,            // what its manifest states; None when it does not say (SYN-037) — information only
    last_applied_at: Option<String>,        // when its changes were last applied here; None if never
    published_changes: i64,                 // how many changes it has published (its manifest's latest sequence); 0 when none yet
}

// One persisted, undismissed notice (SYN-066, CFR-060).
struct ConflictNotice {
    notice_id: String,
    kind: ConflictNoticeKind,
    record_kind: RecordKind,
    record_identity: String,                // canonical string of the CFR-012 key
    record_label: String,                   // human-readable, captured when raised
    other_device_id: String,
    other_device_name: String,
    raised_at: String,
}

// Exactly CFR-060's reportable outcomes.
enum ConflictNoticeKind {
    OverruledEdit,
    OverruledRemoval,
    DroppedChild,
    NaturalKeyCollision,
    DuplicateName,
}

// Exactly SYN-021's synced kinds.
enum RecordKind {
    Account,
    Category,
    Asset,
    Transaction,
    FeeSchedule,
    FeeCatchUpPosition,
    AssetPrice,
    CurrencyPair,
    CurrencyRate,
    HoldingNote,
    PortfolioSetting,   // a portfolio-wide setting by its name: the reference currency (GPF-011)
    ReportedSplit,      // a split a price provider reports for an asset, by asset and date (MKT-230)
    Profile,            // a profile, by its identifier (PFL-060)
}

// A holding whose merged ledger breaks an invariant (CFR-042). Derived on read, never stored.
struct InconsistentHolding {
    account_id: String,
    account_name: String,
    asset_id: String,
    asset_name: String,
    reason: HoldingInconsistency,
}

// Shared with account-contract.md (HoldingDetail.inconsistency).
enum HoldingInconsistency {
    Oversold { quantity: String },          // decimal text; the replayed quantity, negative by construction
    CashOverdrawn { amount: i64 },          // micros, account currency; the replayed cash balance, negative
}

// Why the last run needs attention (SYN-063). Any number may apply at once.
enum SyncFailure {
    UnreadableFiles { count: u32 },         // SYN-034
    UpdateRequired { data_format_version: u32 }, // SYN-035
    FolderUnavailable { problem: FolderProblem }, // SYN-069
    PortfolioReset,                         // SYN-084 — the device has paused itself
}

// Outcome of one run — the return value of sync_now / resume_sync. An automatic run's outcome
// reaches the frontend through get_sync_status after SyncCompleted, never as an event payload.
struct SyncReportView {
    published_changes: u32,
    applied_changes: u32,
    held_back_changes: u32,
    dropped_changes: u32,                   // CFR-032
    notices_raised: u32,
    failures: Vec<SyncFailure>,             // empty when the run completed cleanly
    completed_at: String,
    status: SyncStatusView,                  // the device state after the run (SYN-084 may have paused it) — the device's state and, after a full run, the roster: held-back changes, notices and inconsistent holdings are read with `get_sync_status`, as for every `SyncStatusView` a command other than `get_sync_status` returns (`enable_sync`, `start_sync_over` and `change_sync_folder` return no roster either)
}
```

Record identity per kind follows CFR-012: accounts, categories, assets, transactions by id; fee schedules and catch-up positions by `account_id + asset_id`; currency pairs by `from + to`; prices by `asset_id + date`; rates by `pair + date`; holding notes by `account_id + asset_id`; profiles by id — the default profile published only once named, every device holding it without a change until then (PFL-064); portfolio settings by `name`; reported splits by `asset_id + date`. On the wire `record_identity` is the canonical string form of that key.

---

## Events

| Event                                                                                                                                                                                                      | Payload                                                      | Rule                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SyncCompleted`                                                                                                                                                                                            | — (none); the frontend re-reads `get_sync_status` on receipt | SYN-064/063 — raised once, after the apply transaction commits, at the end of every run (automatic, launch inside `apply_due_fee_deductions`, `sync_now`, `resume_sync`, the publication `leave_sync` starts with) that applied at least one change, and at the end of a join, **or** whose `failures`, `paused` state, held-back count or undismissed notice count differ from the previous run's — so a background reset, format gate, unavailable folder, a change held back or a notice reaches the shell indicator without polling. The event carries nothing: the frontend treats it as a global refresh — every view that shows synced data reloads once — and re-reads `get_sync_status` for the device state the run left behind (`sync_now` / `resume_sync` still return their `SyncReportView` directly) |
| `AccountUpdated`, `TransactionUpdated`, `AssetUpdated`, `CategoryUpdated`, `AssetPriceUpdated`, `FeeScheduleUpdated`, `CurrencyRateUpdated`, `HoldingNoteUpdated`, `CurrencyPairUpdated`, `ProfileUpdated` | as today                                                     | SYN-064 — raised by local writes only; applying another device's change raises none of them (the run's single `SyncCompleted` covers everything it applied)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |

---

## Cross-contract amendments (applied in their own contracts)

- `account-contract.md` — `HoldingDetail` gains `inconsistency: Option<HoldingInconsistency>` (SYN-040, CFR-042); `AccountSummary` gains `has_inconsistent_holding: bool` (SYN-040); both derived on read. `FeeSchedule.last_applied_period` is the derived read of the synced catch-up record (CFR-044, FEE-043). `apply_due_fee_deductions` runs the launch sync first (SYN-060). `Account.name` uniqueness and `update_account`'s `NameAlreadyExists` bind the name being set (CFR-035).
- `account-contract.md`, `asset-contract.md`, `currency-contract.md` — applied changes raise no event of their own; their views subscribe to `SyncCompleted` (SYN-064).
- `asset-contract.md` — `Asset.category` resolves to the default category when the stored category stands removed (CFR-030); `update_category`'s `DuplicateName` binds the name being set (CFR-035).
- `account-contract.md` — `Account.profile_id` reads as the default profile when the stored profile stands removed (PFL-061); `rename_profile`'s `ProfileNameAlreadyExists` binds the name being set (PFL-062).

---

## Changelog

- 2026-11-29 — #525 (SYN-038, FRA-051): data format version 23: `TransactionType` gains `Fraction`, the synced transaction record gains `operation_group_id`. No command changed.
- 2026-11-29 — #524 (SYN-038, SHX-053): data format version 22: the synced transaction record gains `spin_off_percentage`. No command changed.
- 2026-11-28 — #957 (SYN-038, SHX-051): data format version 21: the synced transaction record gains `share_exchange_id` and `value_received`, and `TransactionType` the values `ShareExchangeGiven`, `ShareExchangeReceived` and `ShareExchangeCash`. No command changed.
- 2026-11-28 — #887 (SYN-038, FXR-103): data format version 20: a synced currency rate's `source` may be `Agent`. Nothing else of the written form moves.
- 2026-11-22 — #425: `SyncCompleted` is also raised when a run's held-back count or undismissed notice count differs from the previous run's (SYN-064).
- 2026-11-15 — #788 (SYN-038, CBM-024): data format version 19: the synced transaction record gains `carried_lots` (a list of `{acquired_on, quantity, cost, free}`). Storage and sync only: the `Transaction` the commands return (`TransactionView`) is unchanged, and no command or type changed.
- 2026-11-09 — #769 (SYN-038, ACC-050): data format version 18: the account record gains `holder`.
- 2026-11-08 — #766 (SYN-038, PFL-060): data format version 17: `RecordKind` gains `Profile`, and the account record `profile_id`.
- 2026-11-07 — #514 (SYN-038, CBM-010): data format version 16 adds `cost_basis_method` to the account record.
- 2026-11-07 — #748 (SYN-034, SYN-038): data format version 15 widens the bound on a figure of money to ±10¹⁸; the written form is version 14's.
- 2026-11-01 — #579 (TRX-024B): `HoldingInconsistency::Oversold.quantity` is decimal text.
- 2026-11-01 — #578 (SYN-038, TRX-024): a non-cash transaction's `quantity` is in hundred-millionths, an older segment's multiplied by 100 on read; data format version 14. No command changed.
- 2026-11-01 — #577 (SYN-038, SPL-010, DIV-023): a split's factor and a dividend's amount leave a transaction's `quantity` for `split_factor` and `dividend_amount`; data format version 13. No command changed.
- 2026-10-31 — #714 (SYN-014, SYN-021, SYN-038): `RecordKind` loses `ColumnMapping`, an import mapper being a file; data format version 12. No command changed.
- 2026-10-25 — #502 (SYN-038, IMP-051): a transaction carries `added_deposit`; data format version 11. No command changed.
- 2026-10-25 — #501 (SYN-014, SYN-021, SYN-038, IMP-023): `RecordKind` gains `ColumnMapping`; a saved mapping is user data for `inspect_sync_folder`; data format version 10. No command changed.
- 2026-10-24 — #510 (SYN-038, TRF-032): `Transaction` gains `transfer_id` and `TransactionType` the values `TransferOut` and `TransferIn`; data format version 9. No command changed.
- 2026-10-19 — #529 (SYN-021, SYN-038, MKT-230): `RecordKind` gains `ReportedSplit`; data format version 6. No command changed.
- 2026-10-18 — TODO-032 (SYN-021, SYN-038): `RecordKind` gains `PortfolioSetting`; data format version 5. No command changed.
- 2026-10-17 — DEBT-131 (SYN-074): the `HeaderRejected` note of `change_sync_folder` says it reads the folder it leaves only for a device that keeps no derivation parameters. No command or type changes.
- 2026-10-11 — DEBT-106 (SYN-074): `change_sync_folder` answers `InstallationHoldsUserData` for a folder that holds the portfolio as another device moved it there. No shape change.
- 2026-10-10 — DEBT-096: read against the code. `start_sync_over` and `change_sync_folder` (empty-folder path) list `PortfolioCreatedElsewhere` (SYN-081), which the first publication answers when a header is already there. The comments of `SyncFolderState` and of the status a command returns say what the code fills; `SyncCompleted` names `leave_sync`'s publication.
- 2026-10-04 — DEBT-069 (SYN-063): every status the interface reads carries `health` (`SyncHealth`), computed by the core from one rule; the commands return `SyncStatusView` / `SyncReportView`, the same fields plus `health`.
- 2026-10-03 — TODO-010 (SYN-063): `RosterEntry.published_changes` added — the manifest's latest sequence. No command, error or event changes.
- 2026-09-27 — TODO-045 (SYN-063): `last_sync_completed_at` is the end of the last run without a failure, stored on the device; a failed run leaves it unchanged. No shape change.
- 2026-10-10 — DEBT-099: `start_sync_over` answers `UpdateRequired` for a folder of a newer data format, or one whose header gives no format this version reads (SYN-071/035).
- 2026-09-19 — SYN-037/063 amended: `SyncStatus.app_version` and `RosterEntry.app_version` added. No command, error or event changes; the manifest's new field is ignored by older builds, so the data format version stays 1 (SYN-038 pins the written form).
- 2026-09-19 — SYN-064 amended (reverses the 2026-09-12 entry): applying a change raises no event of its own; one `SyncCompleted` per run that applied changes or whose failures or paused state changed, raised after the apply commits, and one per join; every view that shows synced data reloads on it
- 2026-09-12 — Events row amended: applied holding notes and currency pairs now raise `HoldingNoteUpdated` / `CurrencyPairUpdated` (SYN-064), so `SyncCompleted` no longer stands in for them
- 2026-08-22 — `SyncCompleted` becomes a bare marker (no `SyncReport` payload; the frontend re-reads `get_sync_status`); `HeaderRejected` added to `enable_sync` and `change_sync_folder` (SYN-051 key-derivation parameter bounds).
- 2026-08-22 — Added by `multi-device-sync` + `sync-conflict-resolution` specs: `inspect_sync_folder`, `enable_sync`, `start_sync_over`, `leave_sync`, `sync_now`, `pause_sync`, `resume_sync`, `get_sync_status`, `rename_sync_device`, `change_sync_folder`, `dismiss_conflict_notice`; types `SyncFolderState`, `FolderProblem`, `SyncStatus`, `RosterEntry`, `ConflictNotice`, `ConflictNoticeKind`, `RecordKind`, `InconsistentHolding`, `HoldingInconsistency`, `SyncFailure`, `SyncReport`; event `SyncCompleted`.
