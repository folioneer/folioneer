# Business Rules — Multi-Device Sync (SYN)

## Context

The user keeps one portfolio but works on more than one computer. Today each installation holds its own isolated copy, so whatever is recorded on one machine is missing on the other. Multi-Device Sync lets every installation converge on the same portfolio: each device records what it changes, publishes those changes into a folder the user already keeps synchronised across machines (Dropbox, Google Drive, OneDrive, Syncthing, …), and applies the changes published by the other devices.

The application itself never talks to a network. It reads and writes files in a local folder; the user's existing cloud client moves those files between machines. Everything written into that folder is encrypted on the device before it is written, with a key derived from a **sync passphrase** the user chooses. The cloud provider holds bytes it cannot read. The local database on each device stays unencrypted, exactly as today — a device in the user's hands is always readable; the encryption protects only the copy that leaves the machine.

This is a **feature spec**: it adds a cross-cutting capability on top of every bounded context that owns persisted user data (`account`, `asset`, `currency` — the portfolio settings included) and introduces a sync surface of its own. It is deliberately scoped to **desktop installations used one at a time**; concurrent editing on two devices is tolerated and merged, but is not the design centre. A possible later extension to a phone is out of scope, and the rules below are written so that it would extend this design rather than replace it. The structural choice — a per-device append-only change log rather than whole-database snapshots — is recorded in ADR-019. The outcome of every concurrent-change situation is specified separately in `sync-conflict-resolution.md` (CFR).

**Vocabulary.** A device's _history_ in a folder is its numbered changes under one folder header (SYN-025): a device that publishes as the origin of a folder begins a new one. Throughout this spec, _transaction_ keeps its portfolio meaning — a recorded purchase, sale, dividend, split, fee deduction, and so on. It never refers to the database mechanism. The sync vocabulary is **change** (one recorded modification of one record), **segment** (a file carrying a batch of changes from one device), **manifest** (a device's published identity card), **area** (the part of the folder one device publishes into), **roster** (the set of manifests — every device sharing the portfolio), **sync cursor** (how far a device has applied another device's changes — distinct from the fee schedule's catch-up cursor, FEE-043), and **logical timestamp** (the per-change ordering value that decides which of two independent edits is the later one). Rates between currencies are **currency rates**, never "exchange rates" — the latter is reserved for a transaction's trade-time rate.

---

## Entity Definition

### SyncDevice

One installation participating in sync. Each device is known to the others by a stable identity it chose for itself when it joined.

| Field         | Business meaning                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `device_id`   | The stable identity of this installation, unique among all devices sharing the folder.                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `device_name` | A user-friendly label ("Laptop", "Office desktop") shown in sync status.                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `folder`      | The location of the synchronised folder on this device.                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `joined_at`   | When this device joined the shared portfolio.                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `paused`      | Whether sync is currently paused on this device (SYN-070). A paused device keeps its identity.                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `portfolio`   | Which folder header this device follows — its creation mark (`created_at`) and its writer (`created_by`) — so a reset or another beginning (SYN-084) is recognised, and that header's derivation parameters, so a move needs nothing of the folder it leaves (SYN-074). A device that does not know the writer compares by creation mark alone; one that does not know the parameters reads them from the folder it leaves, and a move with that folder out of reach is refused as the folder being unavailable (SYN-069). |

### Change

One recorded modification of one record on one device. Changes are the unit of exchange between devices.

| Field               | Business meaning                                                                                                                                                                                      |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `device_id`         | The device on which the change was made.                                                                                                                                                              |
| `sequence`          | The position of this change in that device's own history; strictly increasing, never reused within a history (SYN-025).                                                                               |
| `logical_timestamp` | The ordering value that decides which of two independent changes to the same record is the later one (CFR-010). Advances past every change the device has seen, so it is never "behind".              |
| `based_on`          | The logical timestamp of the record state this change was made against; absent for a creation. Decides whether the change is concurrent with what another device holds (CFR-011).                     |
| `record_kind`       | What kind of record changed (account, category, asset, transaction, fee schedule, fee catch-up position, asset price, reported split, currency pair, currency rate, holding note, portfolio setting). |
| `record_identity`   | Which record changed — the record's own identity, as defined per kind in CFR-012.                                                                                                                     |
| `operation`         | Whether the record was created, updated, or removed.                                                                                                                                                  |
| `origin`            | Whether the user made the change or the application generated it on its own (CFR-016).                                                                                                                |
| `content`           | The full state of the record after the change; absent for a removal.                                                                                                                                  |

### Tombstone

What a removal leaves behind (CFR-015): stands in for the removed record when a later or earlier change to it arrives. Kept permanently; re-derived by replaying the history on a rebuild.

| Field               | Business meaning                                          |
| ------------------- | --------------------------------------------------------- |
| `record_kind`       | The kind of the removed record.                           |
| `record_identity`   | Its identity (CFR-012).                                   |
| `logical_timestamp` | The removal's logical timestamp.                          |
| `origin`            | Whether the user or the application removed it (CFR-016). |
| `removed_by`        | The device that removed it, named in conflict notices.    |

### ConflictNotice

A persisted notice of an outcome CFR-060 lists as reportable, shown in sync status until the user dismisses it.

| Field          | Business meaning                                                                                      |
| -------------- | ----------------------------------------------------------------------------------------------------- |
| `notice_id`    | Identifies the notice, so it can be dismissed individually.                                           |
| `kind`         | Overruled edit, overruled removal, dropped child, natural-key collision, or duplicate name (CFR-060). |
| `record`       | The record concerned — kind, identity, and a human-readable label captured at the time.               |
| `other_device` | The device whose change prevailed or removed the parent.                                              |
| `raised_at`    | When the notice was raised.                                                                           |
| `dismissed`    | Whether the user has dismissed it.                                                                    |

### SyncCursor

How far this device has applied another device's history.

| Field             | Business meaning                                                                                                       |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `device_id`       | The other device.                                                                                                      |
| `applied_through` | The last of that device's changes this device has taken in — applied, or held back pending a missing record (SYN-041). |

### HeldBackChange

A change received from another device that cannot be applied yet because it refers to a record this device has not received (SYN-041). Kept on the device until it can be applied or is discarded.

| Field         | Business meaning                                                                                                                  |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `change`      | The change itself, exactly as received.                                                                                           |
| `waiting_for` | What would unblock it: a record (kind and identity) not yet received, or a state of its own record (`based_on`) not yet received. |
| `held_since`  | When it was first held back, shown in sync status.                                                                                |

### ReceivedState

A state of a record this device received from another device — applied, since superseded, dropped or ignored — kept so that a change based on it is never held back waiting for it (CFR-011). One per record and logical timestamp, kept on the device, never synced, forgotten on a start over (SYN-071) and when the device leaves sync (SYN-082).

| Field               | Business meaning                                  |
| ------------------- | ------------------------------------------------- |
| `record_kind`       | The kind of the record.                           |
| `record_identity`   | Its canonical identity (CFR-012).                 |
| `logical_timestamp` | The logical timestamp of a state received for it. |

### Manifest

A device's published identity card, the only published file that is rewritten in place (SYN-037).

| Field                 | Business meaning                                                                                                                                                |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `device_id`           | The publishing device.                                                                                                                                          |
| `device_name`         | Its current name.                                                                                                                                               |
| `data_format_version` | The data format of the application that last published from this device.                                                                                        |
| `app_version`         | The released version of the application that last synced from this device; absent from a manifest written before the field existed. Information only (SYN-037). |
| `latest_sequence`     | The last change this device has published.                                                                                                                      |

### Segment

A published file carrying a consecutive batch of one device's changes.

| Field                 | Business meaning                                        |
| --------------------- | ------------------------------------------------------- |
| `device_id`           | The publishing device.                                  |
| `first_sequence`      | The first change in the batch.                          |
| `last_sequence`       | The last change in the batch.                           |
| `data_format_version` | The data format the changes are expressed in (SYN-035). |

### FolderHeader

The one readable file in the folder: what every device needs to derive the encryption key from the passphrase, and to check the passphrase before anything is rebuilt. Contains no secret.

| Field                   | Business meaning                                                                                                                                            |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `derivation_parameters` | The public inputs (salt and cost settings) every device combines with the passphrase (SYN-051).                                                             |
| `passphrase_check`      | An encrypted marker that decrypts correctly only with the right passphrase (SYN-055).                                                                       |
| `data_format_version`   | The data format of the device that created the portfolio.                                                                                                   |
| `created_at`            | The creating device's logical timestamp at creation, with its identity; decides between two headers (SYN-081).                                              |
| `created_by`            | The identity of the device that wrote the header. Two devices at the same logical clock write the same timestamp; this tells their headers apart (SYN-074). |

---

## Business Rules

### Setup and Joining (010–019)

**SYN-010 — Opt-in (frontend + backend)**: Sync is off by default. An installation behaves exactly as today until the user enables sync on it. Enabling on one device never affects another.

**SYN-011 — Enabling requires a folder and a passphrase (frontend + backend)**: To enable sync the user designates the synchronised folder on this device and supplies the sync passphrase. The passphrase is entered twice when it is being chosen for the first time (the folder holds no portfolio yet) and once when joining an existing portfolio.

**SYN-012 — Passphrase minimum length (frontend + backend)**: The passphrase must be at least 12 characters. No composition requirement is imposed. A strength indication is shown while typing and is advisory only.

**SYN-013 — First device publishes the whole portfolio (backend)**: When the folder holds no portfolio, enabling sync creates the folder header and publishes this device's complete current portfolio as its first segment — one creation change per record, all stamped with that segment's logical timestamp — then its manifest. That segment starts the device's history in the folder: its changes are numbered from 1 (SYN-025), whatever the device recorded or published before. Nothing the user already recorded is left behind. If publishing fails partway (folder unwritable, out of space), the action is rejected with a specific error, what was written is removed, and sync stays disabled.

**SYN-014 — Joining device must hold no user data (backend)**: When the folder already holds a portfolio, the joining device must have **no record that carries user data** — no accounts, no user-created assets or categories, no transactions, no price or currency rate the user typed or an AI agent recorded (MKT-103, FXR-103); system-seeded records (SYN-027), automatically fetched observations, currency pairs and portfolio settings (FXR-120 to FXR-125) do not count: a pair, however it came to exist, holds nothing of its own, and the rebuild replaces it (SYN-083); only a rate the user typed or an AI agent recorded under it counts. It rebuilds its local portfolio by replaying the shared history (SYN-036). An installation holding user data cannot join; the action is rejected with a specific error stating that a fresh installation is required, and nothing is changed. The refusal comes when the folder is chosen, before any passphrase is asked; starting over in that folder with this device's portfolio stays open to it (SYN-053, SYN-071), whether it left sync or never shared that portfolio. (A device that previously synced this same portfolio and paused does not join — it resumes, SYN-073.) A default profile with no name counts as no data; a named profile, the default one renamed included, does (PFL-011, PFL-064).

**SYN-015 — Wrong passphrase is detected (frontend + backend)**: Joining with a passphrase that does not match the one the portfolio was encrypted with is rejected with a specific error before anything is rebuilt (SYN-055). The error states only that the passphrase does not match.

**SYN-016 — Device identity (backend)**: On enabling, the device generates a stable random identity (a version-4 UUID, whose collision chance is negligible) and keeps it for its lifetime; two devices sharing a folder never present the same identity.

**SYN-017 — Honest positioning (frontend)**: Every surface that enables or explains sync states that the shared copy is encrypted and that the local copy on each device is not. The wording never implies that the data on this machine is protected by the passphrase.

**SYN-018 — Device name (frontend + backend)**: On enabling, the user gives the device a name shown in every device's sync status. The name is required and non-blank.

**SYN-019 — Folder validation (frontend + backend)**: The designated folder must exist and be writable; otherwise enabling is rejected with a specific error. A folder that holds a portfolio created under a data-format version newer than this device can read is rejected with the update-required error (SYN-035).

### Recording Changes (020–029)

**SYN-020 — Every write is recorded (backend)**: On a device with sync enabled — paused or not (SYN-070) — every creation, update, and removal of a synced record **made on this device** produces exactly one change, recorded together with the write it describes so that neither can exist without the other. A write the application makes on its own is first compared as CFR-020 compares an incoming change (CFR-016); if it does not outrank the record's current state it is not made and no change is recorded. Applying another device's change never records a change; a write made on this device during a sync records its change as any other. Every synced record keeps the logical timestamp, origin, and device of the change that produced its current state (CFR-014).

**SYN-021 — Synced records (backend)**: The following kinds of records are synced: accounts, categories, assets, transactions (every type, including generated fee deductions), fee schedules, fee catch-up positions (CFR-044), asset prices, reported splits (MKT-230), currency pairs, currency rates, holding notes, portfolio settings (FXR-120 to FXR-125: the reference currency, GPF-011). A change on any of these is recorded and published. Record identity per kind is defined in CFR-012; fee schedules, catch-up positions, and currency pairs take their identity from their natural key (CFR-034). Profiles are synced too (PFL-060).

**SYN-022 — Derived data is never synced (backend)**: Holdings, performance figures, and every other value the application computes from synced records are not synced. Each device recomputes them. Two devices holding the same records therefore show the same figures.

**SYN-023 — Device-local data is never synced (backend)**: Data that describes this installation rather than the portfolio — scheduled download configuration and run history, the External provider chosen on this computer (MKT-214), the moment this device last fetched prices (MKT-201) and why its last fetch could not price each asset (MKT-220), window layout, the release whose notes the user last saw, the setting that lets AI agents connect and the marks of what an AI agent recorded on this device (AGT-022, AGT-045), the import mapper each imported file's folder remembers (IMP-020C), and the sync configuration itself (device identity, folder, cursors) — stays on the device. The device name and the application version travel via the manifest (SYN-037), not as synced records. The profile in use is device-local too (PFL-012).

**SYN-024 — Removal leaves a trace (backend)**: Removing a synced record produces a change that records the removal and leaves a permanent tombstone (CFR-015). A removal that cascades — an account taking its transactions, holding notes, and fee schedules with it — produces one removal change and one tombstone per removed record, so every device removes the same set. Without these traces, another device would have no way to learn the records are gone and would bring them back.

**SYN-025 — Changes are ordered per device (backend)**: Every device numbers its own changes strictly increasingly, from 1. Within a history numbers are never reused, even after the change is published or the application restarts. A device that publishes its portfolio as the origin of a folder — the first enabling (SYN-013), starting over (SYN-071), a move to a folder that holds no portfolio (SYN-074) — begins a new history there: it numbers from 1 again, and what it had numbered before belongs to the history it left, so a device that joins reads every area from 1 without a gap (SYN-036).

**SYN-026 — History recorded while not yet publishing is never lost (backend)**: Records created, updated, or removed before sync was first enabled are included in the first segment (SYN-013). Changes recorded while sync is paused (SYN-070) are published on resume (SYN-073). There is no period of a device's history that sync cannot see — a joiner's currency pairs and portfolio settings apart, which the rebuild replaces (SYN-083).

**SYN-027 — System-seeded records are never synced (backend)**: Records the application creates on its own with a fixed, deterministic identity — the cash asset per currency and the cash category (CSH-011, CSH-017) — are not synced. Applying a change that refers to such an identity ensures the record exists locally, through the same idempotent seeding the application already performs at account creation (CSH-010); these identities are therefore never held back (SYN-041). The default profile exists the same way, though a rename of it is recorded and synced (PFL-064).

### Exchanging Changes (030–039)

**SYN-030 — Each device writes only in its own area (backend)**: Inside the synchronised folder, every device publishes into an area named by its identity. A device never writes into another device's area, with exactly two exceptions, each stated where it applies: the folder header is written once by the first device (SYN-013, SYN-081), and start-over clears the whole folder (SYN-071).

**SYN-031 — Published segments are never modified (backend)**: A device publishes changes by adding new segment files; it never rewrites or truncates a segment it has already published. This is what lets ordinary cloud clients move the files safely: there is never a file that two machines write, and a file is complete the moment it exists.

**SYN-032 — Files appear whole or not at all (backend)**: A segment or manifest becomes visible to other devices only once it is complete. A file that is still being written, or that arrived partially through the cloud client, is never mistaken for a finished one.

**SYN-033 — Sync cursors make steady-state sync incremental (backend)**: For every other device, this device remembers the last change it has taken in — applied or held back (SYN-041) — and reads only what comes after. Re-reading a device's whole history is never required once it has been taken in.

**SYN-034 — Unreadable segments and manifests are skipped and reported, never applied (backend)**: A segment or manifest that cannot be decrypted or whose content fails validation is ignored, the failure is surfaced in sync status (SYN-063), and the file is retried at the next sync. Content also fails validation when a stored `quantity` passes ±10¹⁷, the limit of TRX-024C, or another figure ±10¹⁸, a trillion units of money, as integers on their scale (TRX-024); a device records no figure past it: a typed one is refused (TRX-020, TRF-011, MKT-021, FXR-021, HNO-011, SPL-011), a fetched price or rate is skipped as one that cannot be saved (MKT-114, MKT-195, SPF-038, SPF-041, FXR-073), and a write whose replay would compute one is refused (TRX-020). A device never applies part of a file. The folder header is not covered here: a header whose passphrase check fails is the reset case (SYN-084).

**SYN-035 — Data format version gate (frontend + backend)**: Every published file carries the data format version of the application that wrote it. A device running an older data format than a file it encounters stops applying changes, keeps recording and publishing its own, and tells the user that the application must be updated before sync can resume. It never applies records it does not understand, and never publishes in a format newer than its own. A device that joins is held to the same gate file by file: a manifest or a segment written in a newer data format refuses the join with the update-required error, like a folder whose header is newer (SYN-019) — never as an incomplete history (SYN-036). When a folder holds both a file in a newer format and a history with a gap, the join reports the first one it meets, reading each device's manifest, then its segments in order. Publishing continues deliberately: the gated device's edits are real user intent and apply on the others once it is updated; where they collide with edits it could not see, CFR-020 and SYN-066 apply as usual. In the other direction, a device applying a change written in an **older** format upgrades it on apply: fields introduced after that format keep their current local value rather than being erased — the one field-level exception CFR-020 names.

**SYN-036 — Published history is complete and never removed (backend)**: Every segment ever published stays in the folder; no device removes segments, its own or another's, except under start-over (SYN-071). A joining device (SYN-014) rebuilds its portfolio by replaying every area from its first segment, in logical-timestamp order across devices (CFR-010); if any area is incomplete the rebuild is rejected with a specific error and nothing is changed.

**SYN-036A — An area without a manifest (backend)**: An area without a manifest — a device that left (SYN-082), or one whose manifest has not reached the folder yet — is replayed all the same. It is complete when its changes run from 1 without a gap (SYN-025), each segment written by that device; one with no segment is complete and holds nothing to replay. A later segment of that area, still on its way at the join, cannot be told apart from one never written: it is applied by a later sync (SYN-060). A portfolio's history is small — a few kilobytes per month — so nothing cleverer is needed.

**SYN-037 — Manifest and roster (backend)**: Every device publishes a manifest in its own area, rewritten in place whenever its name, data format version, or latest published change advances. The manifest also states the released version of the application that wrote it — the version the rest of the interface shows. A device rewrites its manifest at every sync it runs, so the roster tells which version each device last synced with. That version is information for the user and gates nothing — the data format version is the only gate (SYN-035). A device ignores a manifest field it does not know, and reads a manifest without the application version as a device whose version is unknown; before a field is added to the manifest within a data format version, the previous release is shown to read the result. The set of manifests is the roster: how every device learns which devices exist, what they are called, and how far each has published. A manifest is rewritten only by its own device. A device that will never return simply stays in the roster; it costs nothing.

**SYN-038 — A data format version pins one written form (backend)**: A data format version stands for one written form of everything a device publishes: the fields and their types of each kind of synced record, every value of every enumeration those records and their envelope carry, and the shape of the folder header, the manifest and the segment. A build writes only the form pinned for its own data format version, and the form pinned for a version that has shipped never changes: a change to any of it arrives as a new data format version, which is what makes the gate of SYN-035 hold for devices that have not been updated. The form pinned for version 1 is the one written from the release that introduced this rule; it differs from earlier releases only by the manifest's application version, which they ignore (SYN-037). Version 2 adds the kind of an asset (AST-030) to the asset record. A device on version 2 applying an asset change written in version 1 gives the asset a kind as AST-036 says. Version 3 adds the value `Agent` to the source of an asset price (MKT-103); nothing else of the written form moves, and a device on version 3 applies a change written in version 1 or 2 as before. Version 4 adds an account's country and wrapper (ACC-041, ACC-043); an account change written in an earlier version leaves them as they are locally, as any field a change does not carry (SYN-035), and an account it creates has neither. Version 5 adds the portfolio settings (SYN-021) as a kind of synced record; a device on an earlier version stops at a version 5 change as SYN-035 says. Version 6 adds the reported splits (MKT-230) as a kind of synced record; a device on an earlier version stops at a version 6 change as SYN-035 says. Version 7 adds the write-off transaction type and its reason (WOF-031); a transaction change written in an earlier version carries no reason, and a device on an earlier version stops at a version 7 change as SYN-035 says. Version 8 removes an account's update frequency (ACC-004); an account change written in an earlier version carries one, which is ignored, and a device on an earlier version stops at a version 8 change as SYN-035 says. Version 9 adds the transfer out and transfer in values to a transaction's type and a transaction's transfer (TRF-032); a transaction change written in an earlier version has no transfer, and a device on an earlier version stops at a version 9 change as SYN-035 says. Version 10 adds the column mappings as a kind of synced record; a device on an earlier version stops at a version 10 change as SYN-035 says. Version 11 adds a transaction's added-deposit mark (IMP-051); a transaction change written in an earlier version carries none, and its transaction is not an added deposit. Version 12 removes the column mappings: no device ever held one, since no window offered it, so no change of that kind exists to apply, and an import mapper is a file of the data folder, not a synced record (IMP-020); a device on an earlier version stops at any change written in version 12, whatever its kind, as SYN-035 says. Version 13 moves a split's factor (SPL-010) and a dividend's net amount (DIV-023) out of a transaction's `quantity`, which is then 0 on both, into `split_factor` and `dividend_amount`; a split or a dividend written in an earlier version is applied with its `quantity` moved to its field, and a device on an earlier version stops at a version 13 change as SYN-035 says. Version 14 writes a `quantity` of a non-cash asset in hundred-millionths (TRX-024); a transaction written in an earlier version is read with that quantity multiplied by 100, a quantity of a Cash Asset, a split or a dividend as written, and one that would then pass the bound fails validation (SYN-034). A device on an earlier version stops at a version 14 change as SYN-035 says. Version 15 widens the bound on a figure of money from 10¹⁵ to 10¹⁸ (SYN-034); nothing of the written form moves, and a device on an earlier version stops at a version 15 change as SYN-035 says instead of finding a wider figure unreadable. Version 16 adds an account's cost basis method (CBM-010); an account change written in an earlier version leaves it as it is locally, as any field a change does not carry (SYN-035), an account it creates is on the weighted average (CBM-012B), and a device on an earlier version stops at a version 16 change as SYN-035 says. Version 17 adds profiles as a kind of synced record and an account's profile (PFL-060); an account change written in an earlier version leaves its profile as it is locally, an account it creates belongs to the default profile, and a device on an earlier version stops at a version 17 change as SYN-035 says. Version 18 adds an account's holder (ACC-050); an account change written in an earlier version leaves it as it is locally (SYN-035), an account it creates has none, and a device on an earlier version stops at a version 18 change as SYN-035 says. Version 19 adds the lots a transfer's sides carry (CBM-024); a transaction change written in an earlier version carries none, its transfer in bringing one lot dated the transfer, and a device on an earlier version stops at a version 19 change as SYN-035 says. Version 20 adds the source `Agent` to a currency rate (FXR-103); nothing else of the written form moves, a device on version 20 applies a change written in an earlier version as before, and a device on an earlier version stops at a version 20 change as SYN-035 says. Version 21 adds the share exchange's three values to a transaction's type and a transaction's share exchange and value of the shares received (SHX-051); a transaction change written in an earlier version has neither, and a device on an earlier version stops at a version 21 change as SYN-035 says. Version 22 adds a spin-off's percentage to a transaction (SHX-053); a transaction change written in an earlier version has none, and a device on an earlier version stops at a version 22 change as SYN-035 says. Version 23 adds the `Fraction` type and a transaction's `operation_group_id` (FRA-051); a transaction change written in an earlier version has no group, and a device on an earlier version stops at a version 23 change as SYN-035 says.

### Merge Outcomes in the Application (040–049)

> The outcome of every concurrent situation is defined in the Sync Conflict Resolution spec (CFR). The two rules below cover only what the application does around those outcomes.

**SYN-040 — Inconsistent holding: what the user sees and can do (frontend + backend)**: An inconsistent holding (CFR-042) is marked as such, with the reason, on the account-details holding row (cross-amends ACD) and in the sync status; the accounts list marks an account that contains one (cross-amends ACC). Its figures are computed from the merged ledger as they stand. The user resolves it by correcting or removing one of the transactions through the existing journal flows; new sales on an inconsistent position, and new purchases against inconsistent cash, are rejected by the existing oversell and insufficient-cash guards until it is resolved.

**SYN-041 — Changes that reference what this device has not received are held back (backend)**: A change is held back, not rejected, when it refers to a record other than the one it changes (its account, its asset, its schedule, …) that this device holds neither as a record nor as a tombstone, or when it is based on a state of its own record (`based_on`) this device has not yet received (CFR-011) — because the other device's area arrived first. It is kept on the device (HeldBackChange), the sync cursor advances past it, and it is applied at the first sync after what it waits for arrives (CFR-031). If what arrives is the tombstone of its account, it is dropped under CFR-032. Held-back changes survive restarts and are counted in sync status (SYN-063).

### Encryption (050–059)

**SYN-050 — Everything published is encrypted on the device (backend)**: No segment or manifest is written into the synchronised folder in readable form. The only readable file is the folder header (SYN-051, SYN-055), which contains no secret and no portfolio content.

**SYN-051 — The key is derived from the passphrase (backend)**: The encryption key is derived from the sync passphrase and the folder header's public derivation parameters through a deliberately slow derivation, so that the passphrase cannot be recovered from the published files by trying candidates quickly. Every device sharing the portfolio derives the same key from the same passphrase.

**SYN-052 — The passphrase is never stored in readable form (backend)**: The passphrase is held only long enough to derive the key. The derived key is kept on the device so that automatic sync (SYN-060) does not prompt for the passphrase on every launch. The passphrase itself is never written to storage, logs, or diagnostics.

**SYN-053 — No recovery (frontend + backend)**: If the passphrase is forgotten, the published copy cannot be decrypted and there is no recovery path. The setup surface states this plainly. Because every device's local copy remains readable, a forgotten passphrase is survivable from any device that still holds the portfolio: the user starts over with a new passphrase from that device (SYN-071): from the Sync section of the Settings dialog on a device where sync is enabled, or, on a device where it is not — one that left sync — from the refusal shown when enabling sync (SYN-014), which needs no passphrase.

**SYN-054 — What the folder host can still see (frontend)**: The setup surface states that whoever hosts the folder can observe file names, sizes, and times — and therefore when and roughly how much the portfolio is used, and how many devices share it — plus the folder header's public derivation parameters; but not accounts, holdings, amounts, or any other content.

**SYN-055 — Passphrase check (backend)**: The folder header carries a marker encrypted under the derived key. A device verifies the passphrase by decrypting the marker before reading or publishing anything else; failure is SYN-015.

### Running Sync (060–069)

**SYN-060 — Automatic sync (backend)**: On a device with sync enabled and not paused, a sync runs on application launch and after recorded changes (SYN-067). A sync publishes this device's unpublished changes, reads every other device's area and its manifest, when it has one (SYN-036A), and applies their unapplied changes. On launch, the sync runs **before** the startup fee catch-up (FEE-040), so generation sees the merged ledger.

**SYN-061 — Manual sync (frontend + backend)**: A visible "Sync now" action runs a sync immediately.

**SYN-062 — Offline is not an error (backend)**: The application never contacts a network. When the cloud client is offline, publishing still succeeds locally and the files travel once connectivity returns. The application reports no error for this condition; it reports only what it can observe — the last successful sync, unreadable files, held-back changes, and an unavailable folder (SYN-069).

**SYN-063 — Sync status (frontend + backend)**: The user can see whether sync is enabled or paused on this device, this device's name and the version of the application it runs (the status states that version whether or not sync is enabled; the interface shows it with the enabled status), when the last successful sync completed — a run that ends with a failure (SYN-034, SYN-035, SYN-069, SYN-084) is not a sync and leaves that moment as it was, and the moment is kept across restarts — the roster with each device's name, the application version its manifest states (or that it is unknown, SYN-037), how many changes it has published (none yet for a device that has joined and published nothing) and the time its changes were last applied here, the count and age of held-back changes (SYN-041), the conflict notices (SYN-066), inconsistent holdings (SYN-040), and any failure from SYN-034, SYN-035, SYN-069, or SYN-084. Conflict notices persist until the user dismisses them; the inconsistent-holding marker is derived on every recomputation and clears by itself when the ledger is valid again. The compact indicator in the header is absent while sync is not enabled (SYN-010); it names its subject in words — the user's devices, "computers" in the interface — and carries its own icon, so it cannot be read as a price refresh (MKT-202 sits beside it); its attention badge carries a tooltip saying that sync needs attention. The status states its health in one word, decided by the core from one rule: "paused" when sync is paused on this device, whatever else it carries; otherwise "needs attention" when it carries a failure, a held-back change, a conflict notice or an inconsistent holding; otherwise "up to date". The Sync section leads with that word and the header's attention badge shows when the word is "needs attention": neither decides, so the two cannot disagree. A device that paused itself after a reset elsewhere (SYN-084) therefore reads "paused": the reset stays listed with its reason among what needs attention in the section, and "Resume sync" is the action offered.

**SYN-064 — A local write and an apply never interleave (backend)**: Publishing and applying run beside the user's work: a local write and the applying of a sync's changes (SYN-065) never interleave — a local write waits only while an apply is in progress, an apply only for a local write in progress — and the write records its change (SYN-020).

**SYN-064A — A sync announces itself once (backend)**: A sync that applied changes — and a join that rebuilt the portfolio — is announced once, by the `SyncCompleted` event, once the changes it applied have become visible together (SYN-065); a sync that applied nothing still raises it when its failures, its paused state, the number of changes held back or the number of undismissed conflict notices differ from what they were when the previous run ended, however that run ended (a failed run included, SYN-063), so the sync status follows a reset, a format gate, an unavailable folder, a change held back or a notice without polling. The number of events therefore never grows with the number of records applied, and no event describes a change that did not become visible. The sync status (SYN-063) is computed at each read: after a sync that raised no event, what else it reports — the last sync's time, the roster — shows at its next read.

**SYN-064B — Views follow the announcement (frontend)**: A window rule, kept here until a validated mock shows it. The window stays usable while a sync runs. On `SyncCompleted`, every view whose content can change through an apply reloads once, and the sync status is read again.

**SYN-064C — Applying raises no domain event (backend)**: Applying a change raises no event of its own — the domain events other rules define (`AccountUpdated`, `TransactionUpdated`, `AssetUpdated`, `CategoryUpdated`, `AssetPriceUpdated`, `FeeScheduleUpdated`, `CurrencyRateUpdated`, `CurrencyPairUpdated`, `HoldingNoteUpdated`, `ProfileUpdated`) are raised by writes made on this device only; SYN-064A's event announces what an apply changed.

**SYN-065 — Applying changes is atomic per sync (backend)**: The changes applied during one sync become visible together. A sync interrupted midway leaves the local portfolio as it was before the sync started, and the next sync picks up from the same sync cursors.

**SYN-066 — Conflict notices (frontend + backend)**: Exactly the outcomes CFR-060 lists produce a persisted conflict notice (ConflictNotice) in sync status, on the device CFR-060 names, naming the record and the other device. Notices survive restarts and persist until the user dismisses them individually, or until the device starts over (SYN-071) or moves to a folder that holds no portfolio (SYN-074); dismissing a notice that no longer exists is rejected with a specific error and changes nothing. The user is never left to discover a lost edit by chance.

**SYN-067 — Changes are published in batches (backend)**: After a recorded change, publishing waits a settling interval of 5 seconds — restarted by each further change, capped at 30 seconds from the first — and then publishes every change recorded since the last segment as one segment. A burst of changes — a price download recording dozens of prices — produces one segment, not one per change.

**SYN-068 — Headless scheduled run (backend)**: The scheduled close-of-day download (SPF) that runs without a window records its price and rate changes (SYN-020) and publishes them (SYN-067) like any other change, after verifying the passphrase check (SYN-055); on mismatch it publishes nothing and leaves the reset for the next launch (SYN-084). It never applies other devices' changes — applying, merging, and recomputing happen at the next application launch (SYN-060).

**SYN-069 — Folder unavailable (frontend + backend)**: When the designated folder cannot be read or written — renamed, unmounted, permission withdrawn — the device keeps recording changes, the sync is reported as failed in sync status with the reason, and the next sync retries. A folder that is reachable but carries no header — the mount point a detached removable volume leaves behind — is reported as the volume not being mounted; the device neither pauses nor publishes anything there, so plugging the volume back in and syncing again picks up where it left off. Nothing is lost: unpublished changes wait until the folder is back, or until the user designates a new folder (SYN-074).

### Managing Sync (070–079)

**SYN-070 — Pause on this device (frontend + backend)**: The user can pause sync on a device. The device stops publishing and applying but keeps recording changes (SYN-020, SYN-026), its identity, its sync cursors, and its derived key. Its local portfolio and the folder are untouched; other devices continue unaffected.

**SYN-071 — Start over with a new passphrase (frontend + backend)**: A device can enable sync into a folder that already holds a portfolio _as a new origin_: after an explicit confirmation stating that every published file will be discarded and every other device will have to rejoin from a fresh installation, the device clears the folder, then proceeds as the first device (SYN-013) under the new passphrase. This is both the passphrase-change path and the forgotten-passphrase path (SYN-053), and the only case in which published history is removed (SYN-036). The confirmation is asked whether or not the folder holds a portfolio. A folder whose header (SYN-019) states a data format version newer than this build's — or states none this build can read — is not started over: it is refused when the folder is chosen and again when starting over is carried out, asking for an update (SYN-035), and nothing of it is removed. A device where sync is enabled keeps its identity (SYN-016); one that left sync takes a new one, as on any enabling (SYN-082). Once it has published as the new origin, the device forgets what it kept of the discarded history: its sync cursors, its held-back changes, its conflict notices and its received states; a start over that fails keeps them. An interrupted clearing leaves the device as it was — enabled under the key it kept, or not enabled — and is finished by starting over again, from where it was first asked: with the header still there the folder is cleared again, and once it holds no portfolio starting over publishes to it as a first device.

**SYN-072 — Rename device (frontend + backend)**: The device name can be changed at any time; it must remain non-blank (SYN-018). The manifest is republished (SYN-037) and the new name appears in other devices' status after their next sync.

**SYN-073 — Resume (frontend + backend)**: A paused device resumes into the same portfolio without re-entering the passphrase: it publishes the changes recorded while paused, then syncs normally. Resuming is rejected with a specific error while the folder is unavailable (SYN-069). Resuming into a folder whose passphrase check no longer matches the kept key is the reset case (SYN-084).

**SYN-074 — Change folder (frontend + backend)**: On a device that is syncing or paused, the user can designate a different folder. The new folder must hold the portfolio the device follows — its passphrase check matches the kept key and its header is the one followed — the same creation mark and the same writer (SYN-084) — as when the folder itself was copied or moved — or hold no portfolio (it carries no header, SYN-011). Into a folder that holds none the device proceeds as a first device (SYN-013) with its current portfolio: a new beginning like starting over, under the kept key and the derivation parameters of the header it follows, which the device keeps, so the passphrase is the same and the folder it leaves need not be reachable (SYN-069) — except for a device that does not know them, which reads them there and is refused as the folder being unavailable when it is out of reach (SyncDevice `portfolio`). The device keeps its identity (SYN-016) and follows the header it wrote; its history there is numbered from 1 (SYN-025), and it forgets what it kept of the history it leaves — its sync cursors, its held-back changes, its conflict notices and its received states (SYN-071) — at the moment it is enrolled there, and not before, so a move that fails keeps them. The header it writes there carries a new creation mark (SYN-013). A move into a folder that holds no portfolio asks to confirm first (SYN-075); a folder that holds the portfolio the device follows is changed to with no confirmation. Nothing is removed from the folder it leaves and nothing there says the portfolio moved: the devices still on it keep syncing among themselves. A move that fails changes nothing: the device stays on its folder with its history, its numbering and what it kept of the others', and what was written in the new folder is removed (SYN-013). The other devices do not follow by changing folder: a folder whose passphrase check matches the kept key but whose header is another one — the portfolio as another device moved it there — is refused with the refusal of a join on an installation that holds data (SYN-014), whatever the device holds, shown as the other refusals of this action are and with no offer to start over; nothing is changed and the device stays on its folder. It joins that folder from a fresh installation. Any other folder is rejected with a specific error.

**SYN-075 — Moving to a folder that holds no portfolio asks to confirm (frontend)**: When Save in "Change folder" (SYN-074) is given a folder that the core reads as usable and holding no portfolio (it carries no header, SYN-011), the move is not made yet: a confirmation names the new folder and says that this computer starts the portfolio there again, that every other computer will have to rejoin from a fresh installation, and that nothing is removed from the current folder. Its actions are "Move to this folder" and "Keep the current folder", which is the filled action and has the focus. Keeping changes nothing and closes both dialogs. Moving makes the change of SYN-074: while it runs the confirmation stays and cannot be dismissed, its two actions inactive and "Move to this folder" showing progress; a move that succeeds closes both dialogs; its refusals — the folder taken by another device first (SYN-081) among them — close the confirmation and are shown in the "Change folder" dialog, which stays open with the folder chosen. A folder the core reads as unusable, or that holds a portfolio, asks nothing: it goes to the change, which accepts or refuses it as SYN-074 says.

### Setup, Leaving, and Recovery (080–084)

**SYN-080 — Joining is atomic (backend)**: If the rebuild performed when joining (SYN-014, SYN-036) is interrupted, the device is returned to its prior state — still holding no user data, not yet a member — and may retry. A half-rebuilt device is never left behind.

**SYN-081 — Two devices enabling into the same empty folder (frontend + backend)**: Immediately before publishing the folder header (SYN-013), a device re-checks the folder. If a header now exists, it does not publish its own: the action is rejected with a specific error stating that another device created the portfolio first, and the user is offered the join path (SYN-014) instead.

**SYN-082 — Leave sync on this device (backend)**: The user can turn sync off for good on a device. The device publishes its unpublished changes, removes its own manifest — it is no longer in the roster — and stops recording, publishing, and applying; its identity, sync cursors, held-back changes, received states, and kept key are discarded; its local portfolio is untouched. Its area stays in the folder (SYN-037) and is still read: every other device, and any device that joins later, applies the changes it published (SYN-036A). Leaving is rejected with a specific error while the folder is unavailable (SYN-069), so unpublished work is never abandoned. A device that has left holds user data and can only rejoin from a fresh installation (SYN-014).

**SYN-083 — Joiner's pre-existing observations, currency pairs and portfolio settings are replaced (backend)**: Asset prices, reported splits and currency rates that a fresh installation fetched before joining, and every currency pair it holds, are discarded by the rebuild (SYN-036) and replaced by the shared portfolio's, so that every device holds the same observations (SYN-022). A rebuild is a replacement, not a merge: CFR does not apply to the discarded local observations. This is the one case in which a currency pair is removed (FXR-014), and nothing tells the user that the pairs declared or the settings chosen here were replaced. The joining device's portfolio settings — its reference currency among them — are discarded the same way and replaced by the shared portfolio's; where the shared portfolio holds none, the default applies (FXR-122) (owner, 2026-10-18).

**SYN-084 — Portfolio reset detected (frontend + backend)**: A device follows one folder header (SyncDevice `portfolio`). Whenever a sync — automatic, manual, or resume — finds a header file whose passphrase check (SYN-055) no longer matches the kept key, the portfolio was started over elsewhere (SYN-071); one whose check matches but that is not the header followed — another creation mark, or another writer — holds the portfolio as another device moved it there (SYN-074), and is handled the same way. Either applies only when the header followed is not among the headers present. A folder that carries no header at all is not a reset: for an enrolled device it means the volume is not mounted (SYN-069). When several header files are present (two devices enabled while offline), the device follows the one it knows and ignores the others. On reset, the device pauses itself, stops publishing, and tells the user that the portfolio was reset and that this device must rejoin from a fresh installation — or leave sync (SYN-082) and keep its local data unsynced. It never publishes under the old key into a reset folder.

---

## Workflow

```
Device A (has data)                    Folder                   Device B (fresh install)
      │                                  │                            │
  enable: folder + passphrase ×2         │                            │
      ├── header + first segment ────────►│ header · A/segment · A/manifest
      │                                  │                            │
      │        ... user records 3 transactions on A ...               │
      ├── one segment (SYN-067) ────────►│ A/segment                  │
      │                                  │                            │
      │                                  │◄──── enable: folder + passphrase ×1 (SYN-014/015)
      │                                  │──── every segment, replayed in order ────►│
      │                                  │                 rebuild (SYN-036), B/manifest
      │                                  │                            │
      │        ... user records 1 account on B ...                    │
      │                                  │◄──── segment ──────────────┤
      │                                  │                            │
  launch / "Sync now" (SYN-060/061)      │                            │
      │◄── B's area from A's cursor ─────┤                            │
  apply atomically, recompute (SYN-065, CFR-041), SyncCompleted            │
```

---

## UX Draft

### Entry Point

Sync is the Sync section of the Settings dialog; it scrolls, and its dialogs open over the Settings dialog, which stays behind them. Disabled, the section offers "Enable sync". Enabled, it leads with one word for its health (up to date, needs attention, paused) and the last sync, beside the routine actions ("Pause sync" / "Resume sync", "Sync now"); then what needs attention; then the computers (SYN-063); then this computer's name and folder, each with its action ("Rename", "Change folder", one dialog each); then, apart, the two actions that cannot be undone ("Leave sync", "Start over"). A compact sync indicator in the application shell shows the last-sync time and surfaces failures and attention items.

### Main Component

Enable-sync modal in two steps: folder picker (validated, SYN-019), then passphrase with the SYN-017/053/054 statements. If the folder already holds a portfolio the modal switches to the join wording (single passphrase entry, fresh-installation requirement). On a computer that holds data the refusal to join says how to join from an empty installation and, under it, offers to start over instead: the modal then becomes the start-over one on the folder already chosen (SYN-053). Opened to start over (SYN-071), the same modal accepts a folder that holds a portfolio on a device that holds data and says that the published copy will be replaced — or, in a folder that holds none, that it holds none — asks the new passphrase twice, and ends with the same confirmation dialog in both cases.

### States

- **Disabled**: single enable action plus the positioning note.
- **Enabling / joining**: progress while publishing or rebuilding; the application is usable once done.
- **Enabled, healthy**: last sync time; a table of computers — this one first — with each one's application version ("version unknown" when its manifest does not state it), how many changes it has published ("Nothing yet" for a computer that joined and published nothing) and its last-applied time.
- **Paused**: the health word is "paused", whatever else the status carries; "Resume sync" offered; what needs attention stays listed below with its reasons.
- **Attention needed**: unreadable file (SYN-034), update required (SYN-035), folder unavailable (SYN-069), held-back changes (SYN-041), conflict notices (SYN-066, dismissable one by one), inconsistent holdings (SYN-040), reset-by-another-device (SYN-084) — each listed with its reason; the health word is "needs attention" unless the device is paused, which a reset makes it (SYN-063).
- **Passphrase mismatch** (SYN-015), **folder invalid** (SYN-019/074), **folder holds the portfolio as another computer moved it** (SYN-074, said as a join refused on an installation that holds data), **another device created the portfolio first** (SYN-081): inline errors in the modal.
- **Moving to a folder that holds no portfolio** (SYN-075): a confirmation that the other computers rejoin from a fresh installation, with "Keep the current folder" the filled action in focus.
- **Installation holds user data** (SYN-014): the modal says why this computer cannot join and how to get there — keep what matters, rename the data folder (named for each system), open the application again and join — and, under it, offers to start over instead (SYN-053).

### User Flow

1. On the first machine, the user enables sync: picks the shared folder, chooses a passphrase twice, names the device. The whole portfolio is published.
2. On the second machine (fresh install), the user enables sync: picks the same folder, enters the passphrase once, names the device. The portfolio is rebuilt locally.
3. The user records on either machine; at the next launch or "Sync now" the other machine shows the same portfolio.
4. If the application is updated on one machine and not the other, the older one stops applying and asks to be updated.
5. If the user pauses sync on the laptop for a trip and records transactions offline, resuming publishes them and the desktop picks them up.

---

## Open Questions

None — the limit on a recorded figure is settled by TRX-020 (#748).
