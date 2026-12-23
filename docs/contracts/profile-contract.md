# Contract — Profile

> Domain: `profile`
> Last updated by: `profile` spec (PFL-011 to PFL-055), `agent-connection` spec (AGT-100B, AGT-100D)

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName", ...payload }` object. The FE matches on `code`.

An account's move to another profile is the account's (`account` contract).

---

## Commands

| Command                | Args                               | Return            | Errors                                                                                                                                                                                                                                                                                                                                    |
| ---------------------- | ---------------------------------- | ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `list_profiles`        | —                                  | `ProfileList`     | `DatabaseError`                                                                                                                                                                                                                                                                                                                           |
| `create_profile`       | `name: String`                     | `Profile`         | `ProfileNameEmpty` (PFL-020), `ProfileNameAlreadyExists` (PFL-020), `DatabaseError`                                                                                                                                                                                                                                                       |
| `rename_profile`       | `profile_id: String, name: String` | `Profile`         | `ProfileNotFound { profile_id }` (PFL-030), `ProfileNameEmpty`, `ProfileNameAlreadyExists` (PFL-020, PFL-030 — binds the name being set), `DatabaseError`                                                                                                                                                                                 |
| `remove_profile`       | `profile_id: String`               | `()`              | `ProfileNotFound { profile_id }`, `ProfileNotEmpty` (PFL-040), `ProfileHoldsArchivedAccounts` (PFL-040 — its accounts are all archived), `DefaultProfileKept` (PFL-040), `DatabaseError` _(implemented in `use_cases/portfolio/profile_in_use/`; the profile in use removed ends every AI agent's session and waiting request, AGT-100B)_ |
| `set_profile_in_use`   | `profile_id: String`               | `()`              | `ProfileNotFound { profile_id }` (PFL-032), `DatabaseError` _(implemented in `use_cases/portfolio/profile_in_use/`; the profile in use chosen again: nothing changes; another one ends every AI agent's session and waiting request, AGT-100D)_                                                                                           |
| `get_profile_overview` | —                                  | `ProfileOverview` | `DatabaseError` _(PFL-055 — implemented in `use_cases/portfolio/profile_overview/`: reads the account summaries and the global performance per profile, none added across profiles; mutates nothing)_                                                                                                                                     |

---

## Shared Types

```rust
// PFL-011 — `DEFAULT_PROFILE_ID` (constant, "default-profile"): the default profile's id.
struct Profile {
    id: String,                          // `DEFAULT_PROFILE_ID` for the default one, named or not (PFL-011)
    name: Option<String>,                // none for the default profile until named (PFL-011)
}

struct ProfileSummary {
    profile: Profile,
    account_count: u32,                  // its accounts, the archived ones left out (PFL-023)
    archived_account_count: u32,         // its archived accounts, which keep it from being removed (PFL-040)
    removable: bool,                     // PFL-040 — it holds no account, archived or not, and is not the default one
}

struct ProfileList {
    profiles: Vec<ProfileSummary>,       // PFL-023 — the default one first, then by name, case ignored, then by id
    in_use: String,                      // the identifier of the profile in use (PFL-012); the default profile's id when the chosen one is gone (PFL-014)
}

struct ProfileOverview {
    rows: Vec<ProfileOverviewRow>,       // PFL-055 — one per profile, in the order of PFL-023; no row adds profiles together
    currency: String,                    // the reference currency every value is in (GPF-011)
    in_use: String,                      // the identifier of the profile in use (PFL-012); the default profile's id when the chosen one is gone (PFL-014)
}

struct ProfileOverviewRow {
    profile: Profile,
    account_count: u32,                  // PFL-023
    value: i64,                          // its accounts' total value, reference-currency micros (ACC-027, ADR-001); 0 without an account
    value_incomplete: bool,              // an account of it with no usable rate hid a non-zero figure (ACC-028)
    ytd_performance_pct: Option<i64>,    // its performance since the start of the year, micro-percent (GPF-031); none without an account or when not computable
}
```

---

## Events

### Published

| Event            | Payload | Rule    |
| ---------------- | ------- | ------- |
| `ProfileUpdated` | —       | PFL-034 |

### Subscribed (frontend re-fetch triggers)

| Event                      | Payload | Rule                                               |
| -------------------------- | ------- | -------------------------------------------------- |
| `ProfileUpdated`           | —       | PFL-034                                            |
| `AccountUpdated`           | —       | PFL-023 (the number of accounts of each profile)   |
| `TransactionUpdated`       | —       | PFL-055 (the figures of the list of every profile) |
| `AssetPriceUpdated`        | —       | PFL-055 (the figures of the list of every profile) |
| `CurrencyRateUpdated`      | —       | PFL-055 (the figures of the list of every profile) |
| `ReferenceCurrencyUpdated` | —       | PFL-055 (the figures of the list of every profile) |

---

## Changelog

- 2026-12-23 — #1308 (AGT-100B, AGT-100D): `set_profile_in_use` and `remove_profile` end every AI agent's session and waiting request once another profile is in use. No signature changed.
- 2026-12-22 — #1318: created from the `account` contract, which held the profiles until they had a context of their own. No code changed for a command.
