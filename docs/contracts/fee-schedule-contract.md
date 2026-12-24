# Contract — Fee schedule

> Domain: `fee_schedule`
> Last updated by: `management-fee-deduction` spec (FEE-030 to FEE-036, FEE-060 to FEE-062, FEE-064, FEE-077, FEE-079), `account` spec (ACC-061), `profile` spec (PFL-051B)

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName", ...payload }` object. The FE matches on `code`.

The fee a schedule owes is the account's to record: `apply_due_fee_deductions` and the one-off fee are in the `account` contract.

---

## Commands

> One recurring schedule per `(account, asset)` pair. `update_fee_schedule`'s DTO omits `frequency` and
> `start_date`, making them structurally immutable (cadence change = delete + recreate, FEE-060).
> `get_period_fee_rate` reads what an annual rate takes each period and whether it is unusually
> low, writing nothing and refusing only a rate a schedule refuses (FEE-035/036).
>
> ACC-061: the commands that create, change or delete a schedule also answer
> `ArchivedAccount { account_id, account_name, transfer_end }` when its account is archived, before
> any other refusal the core's rules make. Each row leaves it out.
>
> PFL-051B: an account of another profile than the one in use is answered as an unknown one —
> `AccountNotFound` on creation, `ScheduleNotFound` on a change, and what a missing schedule gives
> on a deletion or a read.

| Command               | Args                                                       | Return                | Errors                                                                                                                                                                                                                                                                                                                                                                                    |
| --------------------- | ---------------------------------------------------------- | --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `create_fee_schedule` | `CreateFeeScheduleDTO`                                     | `FeeSchedule`         | `AccountNotFound { account_id }` (FEE-032), `ManagementFeesDisabled` (FEE-077), `InvalidDate` (FEE-032), `RateNotPositive` (FEE-032), `RateAboveHundred` (FEE-032 — at or above 100 %), `EndBeforeStart` (FEE-032), `ScheduleAlreadyExists` (FEE-031), `DatabaseError` (also FEE-079 — an asset that does not exist is not kept) _(implemented in `use_cases/transaction/fee_schedule/`)_ |
| `update_fee_schedule` | `UpdateFeeScheduleDTO`                                     | `FeeSchedule`         | `ScheduleNotFound` (FEE-060), `InvalidDate` (FEE-032), `RateNotPositive` (FEE-032), `RateAboveHundred` (FEE-032 — at or above 100 %), `EndBeforeStart` (FEE-032), `DatabaseError` _(implemented in `use_cases/transaction/fee_schedule/`)_                                                                                                                                                |
| `delete_fee_schedule` | `account_id: String, asset_id: String`                     | `()`                  | `DatabaseError` (FEE-062 — silent on missing schedule, mirrors `delete_account`) _(implemented in `use_cases/transaction/fee_schedule/`)_                                                                                                                                                                                                                                                 |
| `get_fee_schedule`    | `account_id: String, asset_id: String`                     | `Option<FeeSchedule>` | `DatabaseError` (FEE-030 — returns `None` when no schedule exists for the pair) _(implemented in `use_cases/transaction/fee_schedule/`)_                                                                                                                                                                                                                                                  |
| `get_period_fee_rate` | `annual_rate_percent_micros: i64, frequency: FeeFrequency` | `PeriodFeeRate`       | `RateNotPositive` (FEE-035 — a rate FEE-032 refuses gives no figure), `RateAboveHundred` (FEE-035 — at or above 100 %)                                                                                                                                                                                                                                                                    |

---

## Shared Types

```rust
// Recurring per-(account, asset) fee schedule (FEE-030). `annual_rate_percent_micros` scaled to
// `frequency` per period (FEE-041). `last_applied_period` is the catch-up cursor (FEE-043): the
// boundary date of the last period settled — generated, skipped (FEE-047), found already deducted
// (FEE-048A) or passed over by a reactivation (FEE-061); None until a first period is settled.
struct FeeSchedule {
    id: String,
    account_id: String,
    asset_id: String,
    annual_rate_percent_micros: i64,     // micro-percent per year (0.20% = 200_000); strictly positive and strictly below 100_000_000 (FEE-032)
    frequency: FeeFrequency,
    start_date: String,                  // a calendar date YYYY-MM-DD, checked (FEE-032); immutable after creation (FEE-060)
    end_date: Option<String>,            // a calendar date YYYY-MM-DD, checked (FEE-032); None = open-ended (FEE-045)
    active: bool,                        // false while paused — no deductions generated (FEE-061)
    last_applied_period: Option<String>, // the cursor, a calendar date YYYY-MM-DD (FEE-043). A record of its own, exposed here as a derived read field
}

// What an annual rate takes each period at a frequency, and whether it is unusually low
// (FEE-035/036). Informative: what a period removes stays FEE-041's.
struct PeriodFeeRate {
    rate_percent_micros: i64,                     // the annual rate ÷ the periods of a year, floored at a micro-percent (FEE-035)
    unusually_low: bool,                          // the annual rate is below 100_000 (0.1 %), whatever the frequency (FEE-036)
    annual_rate_if_period_percent_micros: Option<i64>, // the annual rate × the periods of a year, when unusually low and the frequency is not `Annually` (FEE-036)
}

// Recurring-fee cadence (FEE-034). periods_per_year: Monthly 12, Quarterly 4, Annually 1.
enum FeeFrequency {
    Monthly,
    Quarterly,
    Annually,
}

// Create a fee schedule (FEE-030). At most one per (account, asset) — ScheduleAlreadyExists otherwise.
// The asset is taken as sent (FEE-032); FEE-079 says what becomes of a schedule on the cash line or
// for an asset that does not exist. A date not written YYYY-MM-DD is refused InvalidDate (FEE-032).
struct CreateFeeScheduleDTO {
    account_id: String,
    asset_id: String,
    annual_rate_percent_micros: i64,
    frequency: FeeFrequency,
    start_date: String,
    end_date: Option<String>,
}

// Edit a fee schedule (FEE-060/061). `frequency` and `start_date` intentionally absent — structurally
// immutable; cadence change = delete + recreate. Identified by (account_id, asset_id).
struct UpdateFeeScheduleDTO {
    account_id: String,
    asset_id: String,
    annual_rate_percent_micros: i64,
    end_date: Option<String>,
    active: bool,
}
```

---

## Events

### Published

| Event                | Payload | Rule    |
| -------------------- | ------- | ------- |
| `FeeScheduleUpdated` | —       | FEE-064 |

---

## Changelog

- 2026-12-24 — #1371 (ACC-061, PFL-051B): the `account` and `profile` specs named among the sources. No command, signature or code changed.
- 2026-12-23 — #1351: added, from the `account` contract. No command, signature or code changed.
