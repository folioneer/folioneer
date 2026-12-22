# Contract — Account

> Domain: `account`
> Last updated by: `account` spec, `financial-asset-transaction` spec, `sell-transaction` spec, `transaction-list` spec, `account-details` spec, `cash-tracking` spec, `cash-dividend` spec, `free-share-distribution` spec, `management-fee-deduction` spec, `interest-credit` spec, `stock-split` spec, `holding-note` spec, `account-performance` spec, `global-performance` spec, `fx-rate` spec, `market-price` spec, `trade-dialog-insights` spec, `agent-connection` spec, `write-off` spec, `transfer` spec, `cost-basis` spec, `profile` spec, `share-exchange` spec, `fraction` spec, `account-fee` spec

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName", ...payload }` object. The FE matches on `code`. Per-command reachable codes are listed in the "Errors" column of each table below. Infrastructure failures surface as `{ code: "DatabaseError" }` (no payload; diagnostic chain preserved server-side via `tracing::error!`).
>
> Rust-internal type organization (per-BC enums, use-case composites, serde tagging) is out of scope for this contract — it documents the BE↔FE frontier, not Rust internals.
>
> **A figure computed past the limit (TRX-020)**: a command that writes an account's transactions, or replays them under another cost basis method (`set_account_cost_basis_method`), is refused with `AmountOutOfRange` (a realized P&L, a cost moved, a holding's realized total) or `UnitPriceOutOfRange` (a unit cost, an average price) when its replay would compute one past a trillion, whatever its row lists; nothing is written.

---

## Commands

### Account CRUD

> ACC-061, ACC-061A, ACC-061B: every command below that writes in an account — its transactions,
> transfers, notes, fee schedules, split marks, edition, move to another profile or deletion —
> also answers `ArchivedAccount { account_id, account_name, transfer_end }` when the account, or
> one a transfer would reach, is archived, before any other refusal the core's rules make. So do
> the `preview_*` commands, as the recording would (the previews of a free-shares grant and of a
> split, only with a fraction); the `validate_*_draft` commands do not. Each row leaves it out.

| Command                         | Args                                               | Return                   | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------- | -------------------------------------------------- | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `get_accounts`                  | —                                                  | `Vec<Account>`           | `DatabaseError` _(the accounts of the profile in use, PFL-051)_                                                                                                                                                                                                                                                                                                                                                                                                           |
| `add_account`                   | `CreateAccountDTO`                                 | `Account`                | `NameEmpty` (ACC-002), `NameAlreadyExists` (ACC-003, PFL-022 — within one profile; binds the name being set), `InvalidCurrency { currency }` (TRX-021), `InvalidCountry { country }` (ACC-041), `WrapperNotAvailable { wrapper }` (ACC-043 — not in the lists), `ProfileNotFound { profile_id }` (PFL-021 — only for a `profile_id` given), `NameOfArchivedAccount` (ACC-064 — an archived account of the profile has the name), `DatabaseError`                          |
| `update_account`                | `UpdateAccountDTO`                                 | `Account`                | `NameEmpty` (ACC-002), `NameAlreadyExists` (ACC-003, PFL-022 — within one profile; binds the name being set), `InvalidCurrency { currency }` (TRX-021), `InvalidCountry { country }` (ACC-041), `WrapperNotAvailable { wrapper }` (ACC-043 — not in the lists, nor the account's own), `CurrencyNotChangeable` (ACC-002A — another currency than the account's own), `NameOfArchivedAccount` (ACC-064 — an archived account of the profile has the name), `DatabaseError` |
| `get_wrapper_lists`             | —                                                  | `WrapperLists`           | `DatabaseError` _(ACC-041A — with the portfolio's country, which it may fail to read; ACC-040, ACC-041E — every country an account or the portfolio may take, by code; the form orders them, ACC-045)_                                                                                                                                                                                                                                                                    |
| `set_account_cost_basis_method` | `account_id: String, method: CostBasisMethod`      | `Account`                | `AccountNotFound { account_id }` (CBM-030), `DatabaseError` _(the method it already has: accepted, nothing recomputed, CBM-031)_                                                                                                                                                                                                                                                                                                                                          |
| `set_account_holder`            | `account_id: String, holder: Option<String>`       | `Account`                | `AccountNotFound { account_id }` (ACC-050), `DatabaseError` _(trimmed; empty or none clears it; the same holder changes nothing, ACC-050A)_                                                                                                                                                                                                                                                                                                                               |
| `get_implied_cost_basis`        | `country: Option<String>, wrapper: Option<String>` | `ImpliedCostBasis`       | _(infallible — CBM-014; a portfolio's country that cannot be read is France: no rule — logged)_                                                                                                                                                                                                                                                                                                                                                                           |
| `get_holding_lots`              | `account_id: String, asset_id: String`             | `HoldingLots`            | `AccountNotFound { account_id }` (CBM-034), `DatabaseError` _(an unknown asset, or one never held: no lot, CBM-034A)_                                                                                                                                                                                                                                                                                                                                                     |
| `archive_account`               | `account_id: String`                               | `Account`                | `AccountNotFound { account_id }` (ACC-063B), `AccountNotEmpty` (ACC-060 — a holding above zero, the cash one included), `DatabaseError` _(already archived: nothing changes, ACC-063A)_                                                                                                                                                                                                                                                                                   |
| `unarchive_account`             | `account_id: String`                               | `Account`                | `AccountNotFound { account_id }` (ACC-063B), `DatabaseError` _(not archived: nothing changes, ACC-063A)_                                                                                                                                                                                                                                                                                                                                                                  |
| `delete_account`                | `id: String`                                       | `()`                     | `DatabaseError` _(ACC-005, ACC-006, ACC-006A — the account and everything it holds deleted together, none of it on a failure midway; TRF-041, TRF-075A — a transfer's side in another account stays; silent on missing row)_                                                                                                                                                                                                                                              |
| `get_account_deletion_summary`  | `account_id: String`                               | `AccountDeletionSummary` | `DatabaseError` _(read-only; counts are 0 if account has no data — no NotFound raised)_                                                                                                                                                                                                                                                                                                                                                                                   |

### Profiles

| Command                   | Args                                     | Return            | Errors                                                                                                                                                                                                                                                                                                   |
| ------------------------- | ---------------------------------------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `list_profiles`           | —                                        | `ProfileList`     | `DatabaseError`                                                                                                                                                                                                                                                                                          |
| `create_profile`          | `name: String`                           | `Profile`         | `ProfileNameEmpty` (PFL-020), `ProfileNameAlreadyExists` (PFL-020), `DatabaseError`                                                                                                                                                                                                                      |
| `rename_profile`          | `profile_id: String, name: String`       | `Profile`         | `ProfileNotFound { profile_id }` (PFL-030), `ProfileNameEmpty`, `ProfileNameAlreadyExists` (PFL-020, PFL-030 — binds the name being set), `DatabaseError`                                                                                                                                                |
| `remove_profile`          | `profile_id: String`                     | `()`              | `ProfileNotFound { profile_id }`, `ProfileNotEmpty` (PFL-040), `ProfileHoldsArchivedAccounts` (PFL-040 — its accounts are all archived), `DefaultProfileKept` (PFL-040), `DatabaseError`                                                                                                                 |
| `move_account_to_profile` | `account_id: String, profile_id: String` | `Account`         | `AccountNotFound { account_id }`, `ProfileNotFound { profile_id }` (PFL-031), `NameAlreadyExists` (PFL-022), `TransferAcrossProfiles` (PFL-033), `NameOfArchivedAccount` (ACC-064 — an archived account of the profile has the name), `DatabaseError` _(the profile it is in: nothing changes, PFL-031)_ |
| `set_profile_in_use`      | `profile_id: String`                     | `()`              | `ProfileNotFound { profile_id }` (PFL-032), `DatabaseError` _(the profile in use chosen again: nothing changes)_                                                                                                                                                                                         |
| `get_profile_overview`    | —                                        | `ProfileOverview` | `DatabaseError` _(PFL-055 — implemented in `use_cases/portfolio/profile_overview/`: reads the account summaries and the global performance per profile, none added across profiles; mutates nothing)_                                                                                                    |

### Account Details

> `get_account_details` is implemented in `use_cases/portfolio/account_details/` — it reads from both the
> account and asset BCs but mutates neither; owned here as the account aggregate is the primary subject.

| Command               | Args                                                                                                                | Return                   | Errors                                                                                                                                                                                                                                                                                                                                                                                                                        |
| --------------------- | ------------------------------------------------------------------------------------------------------------------- | ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `get_account_details` | `account_id: String, as_of_date: Option<String>` — none = live view (today); a date = read-only past reconstruction | `AccountDetailsResponse` | `AccountNotFound { account_id }` (ACD-012), `InvalidDate` _(no rule — an as-of date that is no ISO date)_, `DateInFuture` _(no rule — an as-of date after today)_, `DatabaseError` (ACD-038) _(in the live view a latest price that is missing or cannot be read leaves the price None and values the holding at its cost basis, MKT-031, PRF-022A; in the as-of view a failed read of the price history is `DatabaseError`)_ |
| `add_split_mark`      | `account_id: String, asset_id: String, date: String` — the reported split's date, ISO                               | `()`                     | `InvalidDate` _(no rule — a date that is no ISO date)_, `AccountNotFound { account_id }` _(no rule)_, `SplitNotUnrecorded` (MKT-237) _(an unknown asset too: it reports no split)_, `DatabaseError`                                                                                                                                                                                                                           |
| `remove_split_mark`   | `account_id: String, asset_id: String, date: String` — the reported split's date, ISO                               | `()`                     | `InvalidDate` _(no rule — a date that is no ISO date)_, `AccountNotFound { account_id }` _(no rule)_, `SplitNotMarked` (MKT-237) _(an unknown asset too: it carries no split mark)_, `DatabaseError`                                                                                                                                                                                                                          |

### Account Summaries

> `get_account_summaries` is implemented in `use_cases/portfolio/account_summary/` — it reads from both the
> account and asset BCs (price lookups for each account's holdings) but mutates neither.

| Command                 | Args                     | Return             | Errors                                                                                                                                                                                                                                                                                                                                  |
| ----------------------- | ------------------------ | ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `get_account_summaries` | `holder: Option<String>` | `AccountSummaries` | `DatabaseError`; a holding whose price lookup fails counts as one with no recorded price, at its cost basis (MKT-031, PRF-022A); the accounts of the profile in use and their total (PFL-050) _(with a holder, trimmed, only its accounts, the total and `holders` staying every account's, ACC-051A; a blank one reads every account)_ |

### Account Performance

> `get_account_performance` is implemented in `use_cases/account_performance/` — it reads from
> both the account BC (transaction replay → as-of-date holdings + cash) and the asset BC (price
> history) but mutates neither; owned here as the account aggregate is the primary subject. Period
> values and metrics are recomputed on read per ADR-013; nothing is persisted. An archived account's
> rows end at the period of its latest transaction (PRF-040A).

| Command                   | Args                                                                                                        | Return                       | Errors                                                                                                                                                                                     |
| ------------------------- | ----------------------------------------------------------------------------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `get_account_performance` | `account_id: String, asset_id: Option<String>` — `Some` scopes the series to one asset's position (PRF-080) | `AccountPerformanceResponse` | `AccountNotFound { account_id }` (PRF-016), `DatabaseError` (PRF-027 — a failed read of the price history included); a holding without a recorded price is worth its cost basis (PRF-022A) |

### Global Performance

> `get_global_performance` is implemented in `use_cases/global_performance/`. With an `account_id` it is the
> single-account series of `get_account_performance`; without one, every account of the profile in use (PFL-050) — or every position of the
> scoped asset — is aggregated in the reference currency (GPF-011–041). Nothing is persisted.

| Command                  | Args                                                   | Return                       | Errors                                                                                                                                                                      |
| ------------------------ | ------------------------------------------------------ | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `get_global_performance` | `account_id: Option<String>, asset_id: Option<String>` | `AccountPerformanceResponse` | `AccountNotFound { account_id }` (GPF-010 — an `account_id` that matches no account), `DatabaseError` _(without `account_id`, the accounts of the profile in use, PFL-050)_ |

### Holdings & Transactions

> Read paths (`get_asset_ids_for_account`, `get_transactions`, `get_account_journal`) and mutation paths (`buy_holding`,
> `sell_holding`, `correct_transaction`, `cancel_transaction`, `open_holding`) live behind a
> single FE-visible surface. Mutation commands coordinate across the account and asset BCs
> (cash-asset seeding, archived-asset guards, etc.). `validate_transaction_draft` checks a
> transaction draft without writing (TRX-062).

| Command                          | Args                                                 | Return                  | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| -------------------------------- | ---------------------------------------------------- | ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `get_asset_ids_for_account`      | `account_id: String`                                 | `Vec<String>`           | `DatabaseError` (TXL-054) — returns empty list for unknown or empty account, never NotFound (TXL-013)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `get_transactions`               | `account_id: String, asset_id: String`               | `Vec<Transaction>`      | `DatabaseError` (TXL-020)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `get_account_journal`            | `account_id: String, filter: JournalFilter`          | `AccountJournal`        | `DatabaseError` (TXL-060) — an unknown account has an empty journal, never `AccountNotFound`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `get_holding_snapshot_as_of`     | `account_id: String, asset_id: String, date: String` | `HoldingSnapshot`       | `InvalidDate` (TDI-012), `DatabaseError` — unknown account/asset yields an empty snapshot `{ quantity: "0", average_price: 0 }`, never NotFound (TDI-010)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `buy_holding`                    | `BuyHoldingDTO`                                      | `Transaction`           | `AccountNotFound { account_id }` (TRX-020), `InvalidDate` (TRX-020), `DateInFuture` (TRX-020), `DateTooOld` (TRX-020), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (TRX-020), `UnitPriceNegative` (TRX-020), `ExchangeRateNotPositive` (TRX-020), `FeesNegative` (TRX-020), `TotalAmountNotPositive` (TRX-020), `TotalAmountBelowFees` (TRX-060 — a typed total that does not cover the fees), `UnitPriceOutOfRange` (TRX-060 — the unit price derived from a typed total does not fit), `InsufficientCash { current_balance_micros, currency }` (CSH-041), `TradeOnCashAsset` (CSH-062), `DatabaseError`, `AmountOutOfRange` (TRX-020)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `sell_holding`                   | `SellHoldingDTO`                                     | `Transaction`           | `AccountNotFound { account_id }` (TRX-020), `InvalidDate` (TRX-020), `DateInFuture` (TRX-020), `DateTooOld` (TRX-020), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (TRX-020), `UnitPriceNegative` (TRX-020), `ExchangeRateNotPositive` (TRX-020), `FeesNegative` (SEL-020), `TotalAmountNotPositive` (TRX-020), `UnitPriceOutOfRange` (SEL-050 — the unit price derived from typed proceeds does not fit), `ClosedPosition` (SEL-012 — nothing held on the sale's date), `Oversell { available, requested }` (SEL-021 — above what was held on the sale's date, `available` that quantity), `CascadingOversell` (SEL-032 / FEE-027 — a back-dated sale that leaves a later sale or write-off oversold on replay, or a later management fee without its shares), `SplitCollapsesPosition` (SPL-021 — a back-dated sale that leaves a later reverse split a position it floors to nothing), `ArchivedAssetSell` (SEL-037), `TradeOnCashAsset` (CSH-062), `DatabaseError`, `AmountOutOfRange` (TRX-020)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `record_fraction`                | `FractionDTO`                                        | `Transaction`           | `AccountNotFound { account_id }`, `ArchivedAssetSell` (SEL-037), `TradeOnCashAsset` (FRA-010 / CSH-062), `QuantityNotPositive`, `FractionNotBelowOneShare` (FRA-010), `ClosedPosition` (FRA-011 — nothing held on the date, an unknown asset included), `Oversell { available, requested }` (FRA-011), `CascadingOversell` (FRA-011), `SplitCollapsesPosition` (FRA-011 / SPL-021), `TotalAmountNotPositive` (FRA-010), `QuantityOutOfRange` (TRX-024C), `UnitPriceOutOfRange`, `AmountOutOfRange` (TRX-020), `InvalidDate`, `DateInFuture`, `DateTooOld` (FRA-010), `FractionGroupAndOperation` (FRA-013A — a group, the empty text included, with an operation), `FractionOperationNotFound`, `FractionOperationOfAnotherAccount`, `FractionOperationOfAnotherAsset`, `FractionOperationOfAnotherType` (FRA-013A — the line named is no split, free shares or share exchange's received side), `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `preview_fraction`               | `FractionDTO`                                        | `FractionView`          | (FRA-025A — refused as recording it would be; nothing written, the operation named given no group) `AccountNotFound { account_id }`, `ArchivedAssetSell` (SEL-037), `TradeOnCashAsset` (FRA-010 / CSH-062), `QuantityNotPositive`, `FractionNotBelowOneShare` (FRA-010), `ClosedPosition` (FRA-011 — nothing held on the date, an unknown asset included), `Oversell { available, requested }` (FRA-011), `CascadingOversell` (FRA-011), `SplitCollapsesPosition` (FRA-011 / SPL-021), `TotalAmountNotPositive` (FRA-010), `QuantityOutOfRange` (TRX-024C), `UnitPriceOutOfRange`, `AmountOutOfRange` (TRX-020), `InvalidDate`, `DateInFuture`, `DateTooOld` (FRA-010), `FractionGroupAndOperation` (FRA-013A — a group, the empty text included, with an operation), `FractionOperationNotFound`, `FractionOperationOfAnotherAccount`, `FractionOperationOfAnotherAsset`, `FractionOperationOfAnotherType` (FRA-013A — the line named is no split, free shares or share exchange's received side), `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `get_fraction_operations`        | `account_id: String, asset_id: String`               | `Vec<Transaction>`      | (FRA-013A — the asset's splits, free shares and share exchanges' received sides in the account, newest first; an unknown asset yields an empty list) `AccountNotFound { account_id }`, `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `remove_operation_group`         | `account_id: String, operation_group_id: String`     | `()`                    | `AccountNotFound { account_id }`, `OperationGroupNotFound` (FRA-041), `ClosedPosition`, `CascadingOversell`, `SplitCollapsesPosition`, `DividendBeforeHolding`, `InsufficientCash { current_balance_micros, currency }` (FRA-041 — a line's guards), `QuantityOutOfRange`, `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `validate_transaction_draft`     | `TransactionDraft`                                   | `TransactionPreview`    | `TransactionDraftTask` — `AccountMissing`, `AssetMissing`, `DateMissing`; `AccountError` — the recording codes (`InvalidDate`, `DateInFuture`, `DateTooOld`, `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive`, `UnitPriceNegative`, `ExchangeRateNotPositive`, `FeesNegative`, `TotalAmountNotPositive`, `DividendRateNotOne` (DIV-022A — a dividend's draft), `TotalAmountBelowFees` (purchase only — a sale has no fee floor, SEL-050), `UnitPriceOutOfRange`, `TradeOnCashAsset` (CSH-062)), for a new sale, the sale recorded in memory: `AccountNotFound { account_id }`, `ClosedPosition`, `Oversell { available, requested }`, `CascadingOversell` and `SplitCollapsesPosition` as `sell_holding` returns them, `DatabaseError` (TRX-062), `AmountOutOfRange` (TRX-020)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `validate_opening_balance_draft` | `OpeningBalanceDraft`                                | `OpeningBalancePreview` | `TransactionDraftTask` — `AccountMissing`, `AssetMissing`, `DateMissing`, `TotalCostMissing`; `AccountError` — `OpeningBalanceOnCashAsset` (CSH-061), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (TRX-044), `InvalidTotalCost` (TRX-045), `InvalidDate`, `DateInFuture`, `DateTooOld` (TRX-046) (TRX-066), `AmountOutOfRange` (TRX-020)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `validate_stock_split_draft`     | `StockSplitDraft`                                    | `StockSplitPreview`     | (SPL-062/063) `TransactionDraftTask` — `DateMissing`; `AccountError` — `SplitFactorNotPositive`, `SplitFactorIsOne`, `AmountOutOfRange` (SPL-011), `InvalidDate`, `DateInFuture`, `DateTooOld`; for a new split only (`correcting` absent): `AccountNotFound { account_id }` (SPL-062), `UnitPriceOutOfRange` (TRX-020 — the average the rescale gives), `ClosedPosition` (SPL-012 — not held today, an unknown asset, or nothing held on the date), `SplitOnCashAsset` (SPL-012), `QuantityOutOfRange` (TRX-024C), `SplitCollapsesPosition` (SPL-021), `CascadingOversell` (SPL-022), `DatabaseError`. A corrected split's position-dependent refusals stay with `correct_transaction` (SPL-063)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `correct_transaction`            | `CorrectTransactionDTO`                              | `Transaction`           | `TransactionNotFound` (TRX-031), `AccountNotFound { account_id }` (TRX-031), `InvalidDate` (TRX-033), `DateInFuture` (TRX-033), `DateTooOld` (TRX-033), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (TRX-033), `UnitPriceNegative` (TRX-033), `ExchangeRateNotPositive` (TRX-033), `FeesNegative` (TRX-033), `TotalAmountNotPositive` (TRX-033), `TotalAmountBelowFees` (TRX-061), `UnitPriceOutOfRange` (TRX-061), `SplitFactorNotPositive` (SPL-030 — a corrected split), `SplitFactorIsOne` (SPL-030), `InvalidTotalCost` (TRX-051 — negative total cost on an opening balance), `ClosedPosition` (SEL-030 — a sale with nothing held just before it), `WriteOffWithoutReason` (WOF-033 — a stored write-off without a reason), `PartOfTransfer` (TRF-031 / TRF-074 — a part of a transfer, its fee in kind and a cash transfer's side included), `PartOfShareExchange` (SHX-031 — a part of a share exchange), `Oversell { available, requested }` (SEL-030 — a sale above what was held just before it, `available` that quantity), `SplitCollapsesPosition` (SPL-030 — a corrected split, or a correction replayed across one re-runs the SPL-012 and SPL-021 guards), `CascadingOversell` (SEL-030 / SEL-032 — a corrected sale or purchase that leaves a later sale, write-off or management fee short; FSD-040 — shrinking a free-share distribution can leave a later sell oversold on replay; FEE-063 — increasing a management-fee removal likewise; FEE-027 — a correction that leaves a later management fee fewer shares than it removes; WOF-032 — a correction that leaves a later write-off above what is held), `DividendBeforeHolding` (DIV-040 / DIV-045 — a dividend dated, or left dated, before its asset was first held), `DividendRateNotOne` (DIV-022A — a dividend corrected to a rate other than 1 when its asset and its account share a currency), `InsufficientCash { current_balance_micros, currency }` (CSH-042 / CSH-051 / DIV-040 — dividend edit re-applies the cash credit on replay), `DatabaseError`, `AmountOutOfRange` (TRX-020 / SPL-011), `FractionNotBelowOneShare`, `FractionWithFeesOrRate` (FRA-030) |
| `cancel_transaction`             | `CancelTransactionDTO`                               | `()`                    | `TransactionNotFound` (TRX-034 / WOF-040), `TransferNotFound` (TRF-040 — a part of a transfer removes the whole transfer, whose errors it returns), `ShareExchangeNotFound` (SHX-040 — a part of a share exchange removes the whole exchange, whose errors it returns), `AccountNotFound { account_id }` (TRX-034), `QuantityOutOfRange` (TRX-024C), `ClosedPosition`, `SplitCollapsesPosition` (SPL-030 — a deletion replayed across a split re-runs the SPL-012 and SPL-021 guards), `CascadingOversell` (SEL-033 / FSD-041 / FEE-027 — replay after cancel can leave a later sell oversold, or a later management fee without its shares, incl. removing a free-share distribution; WOF-032 — or a later write-off above what is held; SHX-012 / SHX-012A / SHX-040 — a later share exchange's given side, or a later transaction of an asset received, left short), `DividendBeforeHolding` (DIV-045 / SHX-040 — removing what first brought an asset in, a share exchange's received side included, while a dividend of it is dated after), `InsufficientCash { current_balance_micros, currency }` (CSH-024 / CSH-051 / DIV-041 / SHX-040 / TRF-075 — deleting a dividend, a share exchange's cash part, a side of a cash transfer or a Fraction (FRA-040), removes a cash credit, which can underflow a later debit on replay), `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `open_holding`                   | `OpenHoldingDTO`                                     | `Transaction`           | `AccountNotFound { account_id }` (TRX-056), `AssetNotFound` (TRX-056), `ArchivedAsset` (TRX-050), `OpeningBalanceOnCashAsset` (CSH-061), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (TRX-044), `InvalidTotalCost` (TRX-045), `InvalidDate` (TRX-046), `DateInFuture` (TRX-046), `DateTooOld` (TRX-046), `DatabaseError`, `AmountOutOfRange` (TRX-020)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

### Cash Transactions

> These commands record cash-only movements (no asset selector, no unit price, no exchange rate)
> and return the persisted `Transaction` so the frontend can mirror the buy/sell flow's success
> path. Edit / delete of Deposit, Withdrawal and Account Fee reuse `correct_transaction` and
> `cancel_transaction` (CSH-023 / CSH-033 / CSH-024 / CSH-034 / AFE-030) — those commands accept any
> `transaction_type` and run the chronological replay across all cash-affecting transactions for
> the account.

| Command              | Args                                                                                           | Return        | Errors                                                                                                                                                                                                                                                                                                  |
| -------------------- | ---------------------------------------------------------------------------------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_deposit`     | `DepositDTO { account_id: String, date: String, amount_micros: i64, note: Option<String> }`    | `Transaction` | `AccountNotFound { account_id }` (CSH-021), `QuantityOutOfRange` (TRX-024C), `AmountNotPositive` (CSH-021), `InvalidDate` (CSH-021), `DateInFuture` (CSH-021), `DateTooOld` (CSH-021), `DatabaseError`, `AmountOutOfRange` (TRX-020)                                                                    |
| `record_withdrawal`  | `WithdrawalDTO { account_id: String, date: String, amount_micros: i64, note: Option<String> }` | `Transaction` | `AccountNotFound { account_id }` (CSH-031), `QuantityOutOfRange` (TRX-024C), `AmountNotPositive` (CSH-031), `InvalidDate` (CSH-031), `DateInFuture` (CSH-031), `DateTooOld` (CSH-031), `InsufficientCash { current_balance_micros, currency }` (CSH-080), `DatabaseError`, `AmountOutOfRange` (TRX-020) |
| `record_account_fee` | `AccountFeeDTO { account_id: String, date: String, amount_micros: i64, note: Option<String> }` | `Transaction` | `AccountNotFound { account_id }` (AFE-010), `QuantityOutOfRange` (TRX-024C), `AmountNotPositive` (AFE-010), `InvalidDate` (AFE-010), `DateInFuture` (AFE-010), `DateTooOld` (AFE-010), `InsufficientCash { current_balance_micros, currency }` (AFE-020), `DatabaseError`, `AmountOutOfRange` (TRX-020) |

### Dividend

> `record_dividend` records a cash dividend attributed to the **paying asset** (`asset_id` is that
> asset, not the Cash Asset) and credits the account's Cash Holding by the account-currency total —
> mirroring how Sell proceeds re-link to cash (CSH-050/012), but leaving the paying asset's holding
> quantity and cost basis untouched (DIV-024). It only ever credits cash, so it is
> never refused with `InsufficientCash` (CSH-080). Edit / delete reuse `correct_transaction` / `cancel_transaction`
> (DIV-040/041) — a dividend **delete** can surface `InsufficientCash` on replay (removing the credit
> may underflow a later debit), via `cancel_transaction`'s existing variant.

| Command           | Args          | Return        | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ----------------- | ------------- | ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_dividend` | `DividendDTO` | `Transaction` | `AccountNotFound { account_id }` (DIV-011), `AssetNotFound` (DIV-011), `AssetNotHeld` (DIV-011 — not held on the dividend's date or before it), `DividendOnCashAsset` (DIV-011 — asset is a Cash Asset), `QuantityOutOfRange` (TRX-024C), `AmountNotPositive` (DIV-021), `InvalidDate` (DIV-021), `DateInFuture` (DIV-021), `DateTooOld` (DIV-021), `ExchangeRateNotPositive` (DIV-022), `TotalAmountNotPositive` (DIV-022 — an amount that converts to nothing in the account's currency), `DividendRateNotOne` (DIV-022A — the asset and the account share a currency and the rate is not 1), `DatabaseError`, `AmountOutOfRange` (TRX-020) |

### Free Share Distribution

> `record_free_shares` records a zero-cost quantity-only corporate event attributed to the
> **distributing asset**: the holding's `quantity` increases by the distributed amount, the cost
> basis is unchanged (average cost dilutes — FSD-022/023), and **no cash moves** (no
> `InsufficientCash`). Edit / delete reuse `correct_transaction` /
> `cancel_transaction` (FSD-040/041) — both can surface `CascadingOversell` on replay, since
> shrinking or removing the free shares can leave a later sell oversold.

| Command                        | Args            | Return                                                                              | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ------------------------------ | --------------- | ----------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_free_shares`           | `FreeSharesDTO` | `Transaction` (the operation's line; with a fraction, its Fraction is not returned) | `AccountNotFound { account_id }` (FSD-011), `AssetNotFound` (FSD-011), `AssetNotHeld` (FSD-011 — no active holding, `quantity = 0` or never held), `FreeSharesOnCashAsset` (FSD-011 — asset is a Cash Asset), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (FSD-021), `InvalidDate` (FSD-021), `DateInFuture` (FSD-021), `DateTooOld` (FSD-021), with a fraction `QuantityNotPositive`, `FractionNotBelowOneShare`, `TotalAmountNotPositive`, `UnitPriceOutOfRange`, `AmountOutOfRange`, `ArchivedAssetSell` (FRA-010, FRA-024 — the fraction given), `QuantityOutOfRange` (TRX-024C — the fraction given, FRA-024A — the whole entitlement), `QuantityNotPositive` (FRA-024A — a negative quantity delivered), `FractionBeforeItsOperation` (FRA-024B), `ClosedPosition`, `Oversell { available, requested }`, `CascadingOversell`, `SplitCollapsesPosition` (FRA-011, FRA-024B — its Fraction), `DatabaseError` — FRA-024C: one refusal refuses all |
| `preview_free_shares_fraction` | `FreeSharesDTO` | `Option<FractionView>`                                                              | `AccountNotFound { account_id }`, `AssetNotFound`, `AssetNotHeld`, `FreeSharesOnCashAsset` (FSD-011), `ArchivedAssetSell`, `QuantityNotPositive`, `FractionNotBelowOneShare`, `TotalAmountNotPositive`, `UnitPriceOutOfRange`, `AmountOutOfRange` (FRA-010), `QuantityOutOfRange` (TRX-024C, FRA-024A), `InvalidDate`, `DateInFuture`, `DateTooOld`, `FractionBeforeItsOperation` (FRA-024B), `ClosedPosition`, `Oversell { available, requested }`, `CascadingOversell`, `SplitCollapsesPosition` (FRA-011), `DatabaseError` — as recording would (FRA-025); without a fraction it answers none, nothing checked                                                                                                                                                                                                                                                                                                                                               |

### Write-off

> `record_write_off` takes a quantity out of a held asset without proceeds, at its cost, no cash
> moving (WOF-020/021); it runs the same use case as the AI agent connection's tool (WOF-056,
> AGT-065), its error `WriteOffError` being `AccountError` plus the use case's `AssetNotFound`
> and `ArchivedAsset`. `correct_write_off` corrects a write-off's date, quantity, reason and note
> (WOF-030); the reason is one of `NetworkFee`, `Dust`, `Lost`, `Other` (`WriteOffReason`).
> Delete reuses `cancel_transaction` (WOF-040).

| Command             | Args                 | Return        | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ------------------- | -------------------- | ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_write_off`  | `WriteOffDTO`        | `Transaction` | `AccountNotFound { account_id }` (WOF-010), `AssetNotFound` (WOF-010 — unknown asset), `ArchivedAsset` (WOF-010), `TradeOnCashAsset` (WOF-010 — a Cash Asset), `ClosedPosition` (WOF-010 — nothing held on the date), `Oversell { available, requested }` (WOF-010 — `available` is held on the date), `CascadingOversell` (WOF-012), `SplitCollapsesPosition` (SPL-021 — before a later reverse split), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (WOF-011), `InvalidDate` (WOF-011), `DateInFuture` (WOF-011), `DateTooOld` (WOF-011), `DatabaseError`                                                                                      |
| `correct_write_off` | `CorrectWriteOffDTO` | `Transaction` | `AccountNotFound { account_id }` (WOF-030), `PartOfTransfer` (TRF-031 — a fee in kind), `TransactionNotFound` (WOF-030 — unknown id, or not a write-off), `ClosedPosition` (WOF-030, WOF-010 — nothing held just before it on the corrected date, itself left out), `Oversell { available, requested }` (WOF-030, WOF-010 — above what was held then, `available` that quantity), `CascadingOversell` (WOF-030, WOF-012 — a later sale or write-off left short), `SplitCollapsesPosition` (SPL-030 — before a later split), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive`, `InvalidDate`, `DateInFuture`, `DateTooOld` (WOF-011), `DatabaseError` |

> `record_split` rescales the position of a held asset by a factor (SPL-010/020): the quantity
> is multiplied, the cost basis is unchanged, no cash moves. Edit / delete reuse
> `correct_transaction` / `cancel_transaction` (SPL-030).

| Command                  | Args             | Return                                                                              | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ------------------------ | ---------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_split`           | `RecordSplitDTO` | `Transaction` (the operation's line; with a fraction, its Fraction is not returned) | `AccountNotFound { account_id }`, `AssetNotFound`, `AssetNotHeld` (not held today), `SplitOnCashAsset`, `ClosedPosition` (nothing held on the date) (SPL-012), `SplitFactorNotPositive`, `SplitFactorIsOne`, `AmountOutOfRange` (SPL-011), `UnitPriceOutOfRange` (TRX-020 — the average the rescale gives), `SplitCollapsesPosition` (SPL-021), `CascadingOversell` (SPL-022), `QuantityOutOfRange` (TRX-024C), `InvalidDate`, `DateInFuture`, `DateTooOld`, with a fraction `QuantityNotPositive`, `FractionNotBelowOneShare`, `TotalAmountNotPositive`, `UnitPriceOutOfRange`, `AmountOutOfRange`, `ArchivedAssetSell` (FRA-010, FRA-024 — the fraction given), `QuantityOutOfRange` (TRX-024C — the fraction given), `FractionBeforeItsOperation` (FRA-024B), `ClosedPosition`, `Oversell { available, requested }`, `CascadingOversell`, `SplitCollapsesPosition` (FRA-011, FRA-024B — its Fraction), `DatabaseError` — FRA-024C: one refusal refuses all |
| `preview_split_fraction` | `RecordSplitDTO` | `Option<FractionView>`                                                              | `AccountNotFound { account_id }`, `AssetNotFound`, `AssetNotHeld`, `SplitOnCashAsset` (SPL-012), `SplitFactorNotPositive`, `SplitFactorIsOne` (SPL-011), `ArchivedAssetSell`, `QuantityNotPositive`, `FractionNotBelowOneShare`, `TotalAmountNotPositive`, `UnitPriceOutOfRange`, `AmountOutOfRange` (FRA-010), `QuantityOutOfRange` (TRX-024C), `InvalidDate`, `DateInFuture`, `DateTooOld`, `FractionBeforeItsOperation` (FRA-024B), `ClosedPosition`, `Oversell { available, requested }`, `CascadingOversell`, `SplitCollapsesPosition` (SPL-021, FRA-011), `DatabaseError` — as recording would (FRA-025); without a fraction it answers none, nothing checked                                                                                                                                                                                                                                                                                           |

### Transfer

> `record_transfer` moves a held asset from one account to another at its cost, no cash moving
> and nothing realized (TRF-020, TRF-023); a quantity received below the quantity sent leaves
> the sending account as a `NetworkFee` write-off of the transfer (TRF-021). Between currencies
> the cost converts at the rate given or, with none, the stored rate of the date (TRF-022). It
> returns every part: the fee in kind when there is one, the transfer out, the transfer in. Its
> error `TransferError` is `AccountError` plus the use case's `AssetNotFound`, `ArchivedAsset`
> and `TransferOfCash`. `correct_transfer` acts on all the parts at once (TRF-030);
> `cancel_transaction` on a part removes them all (TRF-040). `get_transfer` reads a transfer as one from its parts (TRF-060);
> `get_transfer_rate` gives the rate a transfer takes when none is given: one within a
> currency, else the stored rate on or before the date, `None` when none is stored (TRF-061).
>
> `record_cash_transfer` moves cash from one account to another on one day (TRF-070): a
> transfer out of the sending account's Cash Asset and a transfer in of the receiving
> account's, returned in that order, under each account's cash guard (TRF-073). Between
> currencies the receiving account gets the amount at the rate given or, with none, the
> stored rate of the date, rounded down (TRF-072). `correct_cash_transfer` corrects both
> sides at once (TRF-074); `cancel_transaction`, `get_transfer` and `get_transfer_rate` serve a
> cash transfer as any transfer (TRF-075, TRF-077). `preview_cash_transfer` and
> `preview_cash_transfer_correction` answer what the receiving account would get and the rate
> used, refused as the recording or the correction would be, nothing written (TRF-072B).

| Command                            | Args                                                           | Return                | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ---------------------------------- | -------------------------------------------------------------- | --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_transfer`                  | `TransferDTO`                                                  | `Vec<Transaction>`    | `AccountNotFound { account_id }`, `TransferToSameAccount`, `TransferAcrossProfiles` (TRF-010), `AssetNotFound`, `TransferOfCash`, `ArchivedAsset`, `ClosedPosition` (nothing held on the date, or before a later split), `Oversell { available, requested }` (TRF-010), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive`, `TransferReceivedAboveSent`, `ExchangeRateNotPositive`, `InvalidDate`, `DateInFuture`, `DateTooOld` (TRF-011), `CascadingOversell` (TRF-012), `SplitCollapsesPosition` (SPL-021 — before a later reverse split), `TransferRateMissing { from_currency, to_currency }`, `TransferRateNotOne` (TRF-022), `DatabaseError`, `AmountOutOfRange` (TRX-020)                                  |
| `correct_transfer`                 | `CorrectTransferDTO`                                           | `Vec<Transaction>`    | `TransferNotFound` (TRF-030 — unknown, or left without a side), `DividendBeforeHolding` (DIV-045 — the transfer in moved after a dividend of its asset), `AccountNotFound { account_id }`, `TransferAcrossProfiles` (TRF-010), `AssetNotFound`, `TransferOfCash`, `ArchivedAsset`, `ClosedPosition`, `Oversell { available, requested }`, `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive`, `TransferReceivedAboveSent`, `ExchangeRateNotPositive`, `InvalidDate`, `DateInFuture`, `DateTooOld`, `CascadingOversell` (TRF-030 — either account left short), `SplitCollapsesPosition`, `TransferRateMissing { from_currency, to_currency }`, `TransferRateNotOne`, `DatabaseError`, `AmountOutOfRange` (TRX-020) |
| `get_transfer`                     | `transfer_id: String`                                          | `TransferView`        | `TransferNotFound` (TRF-060 — unknown, or left without a side), `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `get_transfer_rate`                | `from_account_id: String, to_account_id: String, date: String` | `Option<i64>`         | `AccountNotFound { account_id }` (TRF-061), `InvalidDate`, `DateInFuture`, `DateTooOld` (TRF-011), `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `record_cash_transfer`             | `CashTransferDTO`                                              | `Vec<Transaction>`    | `AccountNotFound { account_id }`, `TransferToSameAccount`, `TransferAcrossProfiles` (TRF-071), `AmountNotPositive` (TRF-071 — the amount sent, or what the receiving account would get), `QuantityOutOfRange` (TRX-024C), `ExchangeRateNotPositive`, `AmountOutOfRange` (TRX-020 — the rate), `InvalidDate`, `DateInFuture`, `DateTooOld` (TRF-071), `InsufficientCash { current_balance_micros, currency }` (TRF-073 — either account short on any day), `TransferRateMissing { from_currency, to_currency }`, `TransferRateNotOne` (TRF-072), `DatabaseError`                                                                                                                                                       |
| `correct_cash_transfer`            | `CorrectCashTransferDTO`                                       | `Vec<Transaction>`    | `TransferNotFound` (TRF-074 — unknown, left without a side, or a transfer of an asset), `AccountNotFound { account_id }`, `TransferAcrossProfiles` (TRF-071), `AmountNotPositive`, `QuantityOutOfRange` (TRX-024C), `ExchangeRateNotPositive`, `AmountOutOfRange` (TRX-020), `InvalidDate`, `DateInFuture`, `DateTooOld`, `InsufficientCash { current_balance_micros, currency }` (TRF-074 — either account left short), `TransferRateMissing { from_currency, to_currency }`, `TransferRateNotOne`, `DatabaseError`                                                                                                                                                                                                  |
| `preview_cash_transfer`            | `CashTransferDTO`                                              | `CashTransferPreview` | `AccountNotFound { account_id }`, `TransferToSameAccount`, `TransferAcrossProfiles`, `AmountNotPositive`, `QuantityOutOfRange`, `ExchangeRateNotPositive`, `AmountOutOfRange`, `InvalidDate`, `DateInFuture`, `DateTooOld`, `InsufficientCash { current_balance_micros, currency }`, `TransferRateMissing { from_currency, to_currency }`, `TransferRateNotOne`, `DatabaseError` — as recording would (TRF-072B)                                                                                                                                                                                                                                                                                                      |
| `preview_cash_transfer_correction` | `CorrectCashTransferDTO`                                       | `CashTransferPreview` | `TransferNotFound`, `AccountNotFound { account_id }`, `TransferAcrossProfiles`, `AmountNotPositive`, `QuantityOutOfRange`, `ExchangeRateNotPositive`, `AmountOutOfRange`, `InvalidDate`, `DateInFuture`, `DateTooOld`, `InsufficientCash { current_balance_micros, currency }`, `TransferRateMissing { from_currency, to_currency }`, `TransferRateNotOne`, `DatabaseError` — as correcting would (TRF-072B, TRF-074)                                                                                                                                                                                                                                                                                                 |

### Share Exchange

> `record_share_exchange` gives one asset for another within an account, the cost moving to the
> shares received and nothing realized but on a cash part (SHX-020 to SHX-024); it returns every
> part. `preview_share_exchange` reads the exchange as recording it would make it, with the same
> checks and errors, nothing written (SHX-052). `correct_share_exchange` acts on all the parts at once (SHX-030), and the window removes an
> exchange through `cancel_transaction` on any of its parts (SHX-040); `get_share_exchange`
> reads an exchange as one from its parts (SHX-050). The same commands record, preview and correct a spin-off (`spin_off: true`, SHX-010B, SHX-030A, SHX-052A). With a `fraction`, `record_share_exchange` returns the parts, then the Fraction recorded with them (FRA-024). Their error `ShareExchangeError` is
> `AccountError` plus the use case's `AssetNotFound`, `ArchivedAsset` and `ShareExchangeOfCash`.

| Command                  | Args                        | Return              | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------------ | --------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_share_exchange`  | `ShareExchangeDTO`          | `Vec<Transaction>`  | `AccountNotFound { account_id }`, `AssetNotFound`, `ArchivedAsset`, `ShareExchangeOfCash`, `ShareExchangeSameAsset` (SHX-010), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (TRX-024G — also a text that is no figure), `InvalidDate`, `DateInFuture`, `DateTooOld`, `TotalAmountNotPositive` (SHX-010 — a cash paid not positive), `ExchangeRateNotPositive` (SHX-010, SHX-011), `UnitPriceNegative` (SHX-011 — a value not positive), `ShareExchangeRateNotOne`, `ShareExchangeRateMissing { from_currency, to_currency }`, `ShareExchangeRateWithoutCash`, `ShareExchangeCashConvertsToNothing` (SHX-010, SHX-010A), `ShareExchangeRateWithoutValue`, `ShareExchangeValueMissing`, `ShareExchangeValueConvertsToNothing` (SHX-011, SHX-011B), `ClosedPosition`, `Oversell { available, requested }`, `CascadingOversell` (SHX-012; `ClosedPosition` also the original not held on a spin-off's date, SHX-012A), `SplitCollapsesPosition`, `UnitPriceOutOfRange` (TRX-020), `AmountOutOfRange` (TRX-020), `SpinOffPercentageOutOfRange`, `SpinOffWithCash`, `SpinOffWithQuantityGiven`, `SpinOffPercentageWithoutSpinOff` (SHX-010B), with a fraction `FractionNotBelowOneShare`, `FractionBeforeItsOperation` (FRA-024, FRA-024B) (FRA-024C — the Fraction's other refusals are the codes above: FRA-010, FRA-011), `DatabaseError`                                                                    |
| `preview_share_exchange` | `ShareExchangeDTO`          | `ShareExchangeView` | `AccountNotFound { account_id }`, `AssetNotFound`, `ArchivedAsset`, `ShareExchangeOfCash`, `ShareExchangeSameAsset` (SHX-010), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (TRX-024G — also a text that is no figure), `InvalidDate`, `DateInFuture`, `DateTooOld`, `TotalAmountNotPositive` (SHX-010 — a cash paid not positive), `ExchangeRateNotPositive` (SHX-010, SHX-011), `UnitPriceNegative` (SHX-011 — a value not positive), `ShareExchangeRateNotOne`, `ShareExchangeRateMissing { from_currency, to_currency }`, `ShareExchangeRateWithoutCash`, `ShareExchangeCashConvertsToNothing` (SHX-010, SHX-010A), `ShareExchangeRateWithoutValue`, `ShareExchangeValueMissing`, `ShareExchangeValueConvertsToNothing` (SHX-011, SHX-011B), `ClosedPosition`, `Oversell { available, requested }`, `CascadingOversell` (SHX-012; `ClosedPosition` also the original not held on a spin-off's date, SHX-012A), `SplitCollapsesPosition`, `UnitPriceOutOfRange` (TRX-020), `AmountOutOfRange` (TRX-020), `ShareExchangeNotFound` (SHX-050 — a preview left without a side), `SpinOffPercentageOutOfRange`, `SpinOffWithCash`, `SpinOffWithQuantityGiven`, `SpinOffPercentageWithoutSpinOff` (SHX-010B), with a fraction `FractionNotBelowOneShare`, `FractionBeforeItsOperation` (FRA-024, FRA-024B) (FRA-024C — the Fraction's other refusals are the codes above: FRA-010, FRA-011), `DatabaseError` |
| `correct_share_exchange` | `CorrectShareExchangeDTO`   | `Vec<Transaction>`  | `ShareExchangeNotFound` (SHX-030), `DividendBeforeHolding` (DIV-045), `InsufficientCash { current_balance_micros, currency }` (CSH-080), `AccountNotFound { account_id }`, `AssetNotFound`, `ArchivedAsset`, `ShareExchangeOfCash` (SHX-010 — the stored assets checked again), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (TRX-024G — also a text that is no figure), `InvalidDate`, `DateInFuture`, `DateTooOld`, `TotalAmountNotPositive` (SHX-010 — a cash paid not positive), `ExchangeRateNotPositive` (SHX-010, SHX-011), `UnitPriceNegative` (SHX-011 — a value not positive), `ShareExchangeRateNotOne`, `ShareExchangeRateMissing { from_currency, to_currency }`, `ShareExchangeRateWithoutCash`, `ShareExchangeCashConvertsToNothing` (SHX-010, SHX-010A), `ShareExchangeRateWithoutValue`, `ShareExchangeValueMissing`, `ShareExchangeValueConvertsToNothing` (SHX-011, SHX-011B), `ClosedPosition`, `Oversell { available, requested }`, `CascadingOversell` (SHX-012; `ClosedPosition` also the original not held on a spin-off's date, SHX-012A), `SplitCollapsesPosition`, `UnitPriceOutOfRange` (TRX-020), `AmountOutOfRange` (TRX-020), `SpinOffPercentageOutOfRange`, `SpinOffWithCash`, `SpinOffWithQuantityGiven`, `SpinOffPercentageWithoutSpinOff` (SHX-010B, SHX-030B), `ShareExchangeKindChanged` (SHX-030B), `DatabaseError`                                                 |
| `get_share_exchange`     | `share_exchange_id: String` | `ShareExchangeView` | `ShareExchangeNotFound` (SHX-050 — unknown, or left without a side), `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

### Interest Credit

> `record_interest` records a zero-cost quantity credit attributed to the **credited asset** —
> the crediting mirror of the fee deduction, reusing the FreeShares mechanics (INT-024): the
> holding's `quantity` rises, the cost basis is unchanged (average cost dilutes), and **no cash
> moves** — except that the account's **Cash Asset is a valid target** (INT-023): crediting it
> raises the cash balance by `quantity` with no Deposit recorded. The amount is entered as
> exactly one of `percent_micros` (of the holding/balance as of the date, INT-022) or
> `quantity` (INT-021). Edit / delete reuse `correct_transaction` / `cancel_transaction`
> (INT-040/041) — a correction that shrinks the credit can surface `CascadingOversell` on replay.

| Command           | Args                | Return        | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ----------------- | ------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_interest` | `RecordInterestDTO` | `Transaction` | `AccountNotFound { account_id }` (INT-011), `AssetNotFound` (INT-011), `AssetNotHeld` (INT-011 — non-cash asset with no active holding; the Cash Asset is exempt), `InterestNotEligible` (INT-012), `InterestAmountInvalid` (INT-021 — both or neither of percent/quantity), `PercentageNotPositive` / `PercentageAboveHundred` (INT-021), `QuantityOutOfRange` (TRX-024C), `QuantityNotPositive` (INT-021/022), `InvalidDate` / `DateInFuture` / `DateTooOld` (INT-021), `DatabaseError` |

### Management Fee

> `record_management_fee` records a one-off quantity-reducing fee attributed to the **charged
> asset**, entered as a percentage or as the resulting quantity — exactly one (FEE-021): the
> holding's `quantity` drops by `floor(holding_as_of(date) × percent)`, or by exactly
> `holding_as_of(date) − resulting_quantity` (FEE-028; `preview_management_fee` returns that removal
> without writing, FEE-029), the cost basis
> is unchanged (average cost concentrates — FEE-022/023), and **no cash moves**. Because it removes
> shares, it can leave a later sell oversold on replay (`CascadingOversell`, FEE-027) — the
> quantity-reducing inverse of the FSD/Sell guards. `create_fee_schedule` / `update_fee_schedule` /
> `delete_fee_schedule` / `get_fee_schedule` manage one recurring per-`(account, asset)` schedule;
> `update_fee_schedule`'s DTO omits `frequency` and `start_date`, making them structurally immutable
> (cadence change = delete + recreate, FEE-060). `get_period_fee_rate` reads what an annual rate
> takes each period and whether it is unusually low, writing nothing and refusing only a rate a
> schedule refuses (FEE-035/036). `apply_due_fee_deductions` is invoked by the
> frontend on app startup to materialize every due **completed** period since each schedule's cursor
> (FEE-040/044), skipping any period the rules refuse (FEE-047). Edit / delete of an individual
> fee deduction reuse `correct_transaction` / `cancel_transaction` (FEE-063): a correction that
> increases the removal can surface `CascadingOversell`; a delete restores shares and is always
> replay-safe. The cumulative Management Fees figures ride on `get_account_details`
> (`HoldingDetail.management_fees`, `AccountDetailsResponse.total_management_fees`).

| Command                    | Args                                                                             | Return                 | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| -------------------------- | -------------------------------------------------------------------------------- | ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_management_fee`    | `ManagementFeeDTO`                                                               | `Transaction`          | `AccountNotFound { account_id }` (FEE-012), `AssetNotFound` (FEE-012), `AssetNotHeld` (FEE-012), `ManagementFeeOnCashAsset` (FEE-012), `QuantityOutOfRange` (TRX-024C), `ManagementFeeAmountInvalid` (FEE-021 — both or neither of percent / resulting quantity), `PercentageNotPositive` (FEE-021), `PercentageAboveHundred` (FEE-021), `ResultingQuantityNegative` (FEE-021), `ResultingQuantityNotBelowHeld { held_quantity }` (FEE-028), `QuantityNotPositive` (TRX-024G, FEE-022 — a percentage that floors to a zero removal), `ManagementFeesDisabled` (FEE-077), `InvalidDate` (FEE-021), `DateInFuture` (FEE-021), `DateTooOld` (FEE-021), `CascadingOversell` (FEE-027), `ClosedPosition` (SPL-012 — the fee empties the position before a later split), `SplitCollapsesPosition` (SPL-021 — the fee leaves a later reverse split a position it floors to nothing), `DatabaseError` |
| `preview_management_fee`   | `account_id: String, asset_id: String, date: String, resulting_quantity: String` | `ManagementFeeRemoval` | `QuantityNotPositive` (TRX-024G), `QuantityOutOfRange` (TRX-024C), `AccountNotFound { account_id }` (FEE-012), `AssetNotFound` (FEE-012), `AssetNotHeld` (FEE-012), `ManagementFeeOnCashAsset` (FEE-012), `ManagementFeesDisabled` (FEE-077), `InvalidDate` / `DateInFuture` / `DateTooOld` (FEE-021), `ResultingQuantityNegative` (FEE-021), `ResultingQuantityNotBelowHeld { held_quantity }` (FEE-028), `DatabaseError` (FEE-029 — no `CascadingOversell`: the replay-integrity guard stays with the recording)                                                                                                                                                                                                                                                                                                                                                                            |
| `create_fee_schedule`      | `CreateFeeScheduleDTO`                                                           | `FeeSchedule`          | `AccountNotFound { account_id }` (FEE-032), `ManagementFeesDisabled` (FEE-077), `InvalidDate` (FEE-032), `RateNotPositive` (FEE-032), `RateAboveHundred` (FEE-032 — at or above 100 %), `EndBeforeStart` (FEE-032), `ScheduleAlreadyExists` (FEE-031), `DatabaseError` (also FEE-079 — an asset that does not exist is not kept)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `update_fee_schedule`      | `UpdateFeeScheduleDTO`                                                           | `FeeSchedule`          | `ScheduleNotFound` (FEE-060), `InvalidDate` (FEE-032), `RateNotPositive` (FEE-032), `RateAboveHundred` (FEE-032 — at or above 100 %), `EndBeforeStart` (FEE-032), `DatabaseError`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `delete_fee_schedule`      | `account_id: String, asset_id: String`                                           | `()`                   | `DatabaseError` (FEE-062 — silent on missing schedule, mirrors `delete_account`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `get_fee_schedule`         | `account_id: String, asset_id: String`                                           | `Option<FeeSchedule>`  | `DatabaseError` (FEE-030 — returns `None` when no schedule exists for the pair)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `get_period_fee_rate`      | `annual_rate_percent_micros: i64, frequency: FeeFrequency`                       | `PeriodFeeRate`        | `RateNotPositive` (FEE-035 — a rate FEE-032 refuses gives no figure), `RateAboveHundred` (FEE-035 — at or above 100 %)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `apply_due_fee_deductions` | —                                                                                | `()`                   | `DatabaseError` (FEE-040/044/047 — frontend-triggered on app startup; a schedule whose account has management fees disabled or is archived (ACC-062) is skipped without moving its cursor, FEE-078; generates due completed periods for every active schedule, skipping and logging any period the rules refuse — an oversell or another refusal; a schedule whose deduction or cursor cannot be saved keeps the periods already generated, stops there for the next run, the other schedules are still applied, and the command then answers `DatabaseError`, FEE-049)                                                                                                                                                                                                                                                                                                                       |

---

### Holding Notes

> One note per (account, asset) pair, with an optional price alarm (HNO-010). The note is read back on
> `HoldingDetail` (`note_*` fields, HNO-040); there is no read command of its own.

| Command               | Args                   | Return        | Errors                                                                                                                                                                                                                                                                                                                                                           |
| --------------------- | ---------------------- | ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `upsert_holding_note` | `UpsertHoldingNoteDTO` | `HoldingNote` | `AccountNotFound { account_id }` (HNO-011), `NoteOnCashAsset` (HNO-011), `NoteOnUnheldAsset` (HNO-011 — the pair has no transaction), `NoteTextEmpty` (HNO-011), `NoteTextTooLong` (HNO-011), `ThresholdNotPositive` (HNO-011), `ThresholdIncomplete` (HNO-011 — a threshold without a direction, or the reverse), `DatabaseError`, `AmountOutOfRange` (HNO-011) |
| `delete_holding_note` | `DeleteHoldingNoteDTO` | `()`          | `DatabaseError` _(HNO-021 — deleting a note that does not exist succeeds)_                                                                                                                                                                                                                                                                                       |

## Shared Types

```rust
struct Account {
    id: String,                          // unique identifier
    name: String,                        // user-defined display name (normalised; unique within its profile, PFL-022)
    bank_name: String,                   // bank brand name, free text; empty when unset (ACC-026)
    currency: String,                    // ISO 4217 currency code (TRX-021)
    management_fees_enabled: bool,       // whether one-off fees and fee schedules are available on this account (FEE-075); a new account starts disabled
    country: Option<String>,             // the account's own country (ISO 3166-1 alpha-2) when one is set, kept even if it equals the portfolio's (ACC-041, ACC-045)
    wrapper: Option<String>,             // identifier of its tax wrapper (ACC-040/043); none when unset
    holder: Option<String>,              // ACC-050 — whose name it is in; none when unset; changed by `set_account_holder`
    profile_id: String,                  // the profile it belongs to (PFL-010); changed by `move_account_to_profile` alone (PFL-031)
    cost_basis_method: CostBasisMethod,  // how it sets the cost of the units that leave it (CBM-010); a new account takes its country's (CBM-011); changed by `set_account_cost_basis_method` alone (CBM-030)
    archived: bool,                      // ACC-060 — put aside, nothing written in it; changed by `archive_account` and `unarchive_account` alone
}

enum TransferEnd { Sending, Receiving }  // ACC-061A — which account of a transfer is archived; none for a write in the account itself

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

struct ImpliedCostBasis {
    method: CostBasisMethod,             // the method a new account would start with (CBM-011, CBM-014)
    country: String,                     // the country it comes from: the wrapper's, the account's or the portfolio's
}

struct HoldingLots {
    method: CostBasisMethod,             // the account's method; no lot under the weighted average (CBM-034)
    lots: Vec<HoldingLot>,               // every lot, oldest first, those taken whole included
}

struct HoldingLot {
    acquired_on: String,                 // YYYY-MM-DD
    quantity: String,                    // units brought in, rescaled by the splits since; decimal text (TRX-024B)
    cost: i64,                           // what they cost when they came in, account currency (micros)
    remaining: String,                   // units still held; "0" once taken whole; decimal text
    free: bool,                          // came at no cost: free shares or interest (CBM-020)
}

enum CostBasisMethod {
    WeightedAverage,                     // every unit at the average cost of all held (TRX-030); an account that existed before (CBM-012)
    Fifo,                                // the oldest lots leave first (CBM-022)
}

struct CreateAccountDTO {
    name: String,
    bank_name: String,                   // empty when unset (ACC-026)
    currency: String,
    management_fees_enabled: bool,       // FEE-075
    country: Option<String>,             // ACC-041
    wrapper: Option<String>,             // ACC-043
    cost_basis_method: Option<CostBasisMethod>, // CBM-011A — the method chosen; none takes the country's (CBM-011)
    profile_id: Option<String>,          // PFL-021 — the profile it goes into; none: the profile in use
    holder: Option<String>,              // ACC-050 — whose name it is in; none or empty: unset
}

struct UpdateAccountDTO {
    id: String,
    name: String,
    bank_name: String,
    currency: String,
    management_fees_enabled: bool,
    country: Option<String>,             // ACC-041 — the window sends the account's current value until it edits it
    wrapper: Option<String>,             // ACC-043
}

// ACC-040 — the wrapper lists and the portfolio's country (ACC-041A, France until one is set).
struct WrapperLists {
    portfolio_country: String,
    wrappers: Vec<Wrapper>,                 // in the lists' order
    countries: Vec<String>,                 // every country, by code (ACC-040, ADR-027); the form's order is the window's (ACC-045)
    offered: Vec<CountryWrappers>,          // the portfolio's and each listed country's wrappers in order, the countries by code (ACC-040)
    generic: Vec<String>,                   // what any other country is offered (ACC-040)
}

struct CountryWrappers {
    country: String,
    wrapper_ids: Vec<String>,               // its own list, then the generic one
}

struct Wrapper {
    id: String,                          // never changes once published
    country: Option<String>,             // None for the generic list
    label_en: String,
    label_fr: String,
    label_de: String,
}

struct AccountDeletionSummary {
    holding_count: u32,       // active holdings in the account
    transaction_count: u32,   // transactions associated with the account
}

struct HoldingSnapshot {
    quantity: String,        // units held as of the queried date (decimal text, TRX-024B), "0" when not held (TDI-010)
    average_price: i64,   // cost basis per unit under the account's method (VWAP, or the lots' cost ÷ quantity under FIFO, CBM-027/032), account currency (micro-units), 0 when never held
}
```

```rust
// Purchase: type is implicit in the command — no transaction_type field
struct BuyHoldingDTO {
    account_id: String,
    asset_id: String,
    date: String,           // ISO date YYYY-MM-DD
    quantity: String,          // decimal text; strictly positive (TRX-020)
    unit_price: i64,        // micro-units, asset currency; zero or positive (TRX-020)
    exchange_rate: i64,     // micro-units; strictly positive (TRX-020)
    fees: i64,              // micro-units, account currency; zero or positive (TRX-020)
    total_amount: Option<i64>, // micro-units, account currency: the all-in total debited, fees included; when given it is stored as typed and the unit price is derived from it (TRX-060)
    note: Option<String>,
}

// Sell: identical fields, separate type — may diverge as sell-specific rules grow
struct SellHoldingDTO {
    account_id: String,
    asset_id: String,
    date: String,
    quantity: String,
    unit_price: i64,
    exchange_rate: i64,
    fees: i64,              // micro-units, account currency; zero or positive (SEL-020)
    total_amount: Option<i64>, // micro-units, account currency: the net proceeds credited, after fees; when given it is stored as typed and the unit price is derived from it (SEL-050)
    note: Option<String>,
}

// Parameters for recording or previewing a Fraction alone (FRA-010, FRA-025A).
struct FractionDTO {
    account_id: String,
    asset_id: String,
    date: String,                  // the day it was paid; TRX-020 bounds
    quantity: String,              // decimal text; strictly positive, below one share
    cash: i64,                     // micros, the cash credited in the account's currency; strictly positive
    operation_group_id: Option<String>, // FRA-012 — the operation group the Fraction joins, any value; None: in no group
    operation_id: Option<String>,  // FRA-013A — the operation it names instead of a group, that transaction's id; it takes that operation's group, or gives it a new one with every part of a share exchange (FRA-013B); None: names none
    note: Option<String>,
}

// Correction: the transaction is named by its account and its id; its asset and its type cannot change
struct CorrectTransactionDTO {
    account_id: String,
    transaction_id: String,
    date: String,
    quantity: String,             // decimal text; a split's correction sends its factor here (SPL-030), a dividend's its net amount (DIV-040)
    unit_price: i64,
    exchange_rate: i64,
    fees: i64,
    total_amount: Option<i64>, // the all-in total typed by the user; on a purchase, a sale or an opening balance the unit price is derived from it (TRX-061, SEL-051, TRX-051); on a Fraction the cash credited, with exchange_rate one and fees zero, else FractionWithFeesOrRate (FRA-030)
    note: Option<String>,
}

struct CancelTransactionDTO {
    account_id: String,
    transaction_id: String,
}
```

> Without a `total_amount` the backend computes the total from the unit price (TRX-026, SEL-023).
> `realized_pnl` is never an input — computed by backend (SEL-024).

```rust
// Opening balance: total_cost set directly by user; no fees, no exchange_rate (TRX-047); no note (TRX-043)
struct OpenHoldingDTO {
    account_id: String,
    asset_id: String,
    date: String,       // ISO date YYYY-MM-DD; must not be future or before 1900-01-01 (TRX-046)
    quantity: String,      // decimal text; strictly positive (TRX-044)
    total_cost: i64,    // micro-units, account currency; zero or positive — zero declares a position with no invested amount (TRX-045)
}

// Cash inflow from outside the application (CSH-020/022). Backend resolves the Cash Asset
// for `account.currency`; user does not pick an asset.
struct DepositDTO {
    account_id: String,
    date: String,           // ISO date YYYY-MM-DD; same TRX-020 / CSH-021 bounds as buy/sell
    amount_micros: i64,     // micro-units, account currency; strictly positive (CSH-021)
    note: Option<String>,
}

// Cash outflow to outside the application (CSH-030/032). Same shape as Deposit; eligibility
// (CSH-080) checked against current Cash Holding balance.
struct WithdrawalDTO {
    account_id: String,
    date: String,
    amount_micros: i64,
    note: Option<String>,
}

// A charge the bank takes from the account's cash, tied to no asset (AFE-010).
struct AccountFeeDTO {
    account_id: String,
    date: String,
    amount_micros: i64,
    note: Option<String>, // which fee it is; None = no note (AFE-010)
}

// Cash dividend paid by a held asset (DIV-011/022). `asset_id` is the PAYING asset; the backend
// credits the account's Cash Holding by `amount_micros × exchange_rate` (account currency) and
// leaves the paying asset's holding untouched (DIV-023/024). No quantity, no unit price, no fees.
struct DividendDTO {
    account_id: String,
    asset_id: String,       // the paying asset (non-cash, held on the dividend's date or before it — DIV-011)
    date: String,           // ISO date YYYY-MM-DD; same TRX-020 / DIV-021 bounds as buy/sell
    amount_micros: i64,     // micro-units, ASSET currency; net dividend received; strictly positive (DIV-021)
    exchange_rate: i64,     // micro-units, asset→account rate; strictly positive; 1_000_000 when currencies match (DIV-022)
    note: Option<String>,
}

// Free shares received at zero cost (FSD-020). `asset_id` is the DISTRIBUTING asset; the backend
// adds `quantity` to that holding, leaves the cost basis unchanged (average cost dilutes —
// FSD-022/023), and touches no cash. No amount, no unit price, no exchange rate, no fees.
struct FreeSharesDTO {
    account_id: String,
    asset_id: String,       // the distributing asset (must be an active, non-cash holding — FSD-011)
    date: String,           // ISO date YYYY-MM-DD; same TRX-020 / FSD-021 bounds as buy/sell
    quantity: String,          // decimal text; free shares received; strictly positive (FSD-021); with a fraction, those delivered, zero or more (FRA-024A)
    note: Option<String>,
    fraction: Option<FractionPartDTO>, // FRA-024 — the fraction sold for cash, recorded with them in one group; None without
}

// FRA-024 — the fraction sold with a split, free shares or a share exchange.
struct FractionPartDTO {
    quantity: String,          // decimal text; strictly positive, below one share (FRA-010)
    cash: i64,                 // micros, the cash credited in the account's currency; strictly positive
    date: Option<String>,      // the day it was paid; None takes the operation's date
}

// FRA-025 / FRA-025A — a Fraction as recording it, with its operation or alone, would make it.
struct FractionView {
    quantity: String,          // decimal text (TRX-024B)
    date: String,              // the day it was paid; with its operation, the operation's date when none was given (FRA-024)
    cash: i64,                 // micros, account currency: the cash credited
    cost: i64,                 // micros: the cost of the fraction taken (FRA-021)
    realized_pnl: i64,         // micros: cash minus cost
    held_after: String,        // decimal text: what is held of the asset on its date once it is replayed
    brought_in: Option<String>, // FRA-024A — decimal text: what its operation brings in, free shares' or an exchange's whole entitlement of the Fraction's asset; None for a split, and for a Fraction alone in no group
}

// A quantity that leaves a holding without proceeds (WOF-020). No amount, no unit price, no
// exchange rate, no fees; the backend takes it out at its cost and touches no cash.
struct WriteOffDTO {
    account_id: String,
    asset_id: String,       // held on the date, not a Cash Asset, not archived (WOF-010)
    date: String,           // ISO date YYYY-MM-DD; TRX-020 bounds (WOF-011)
    quantity: String,          // decimal text; strictly positive (WOF-011)
    reason: WriteOffReason, // NetworkFee | Dust | Lost | Other
    note: Option<String>,
}

// A holding moved between two accounts (TRF-011); the difference between the quantities is
// the fee in kind (TRF-021).
struct TransferDTO {
    from_account_id: String,
    to_account_id: String,       // another account (TRF-010)
    asset_id: String,            // not a Cash Asset, not archived (TRF-010)
    date: String,                // ISO date YYYY-MM-DD; TRX-020 bounds (TRF-011)
    quantity_sent: String,          // decimal text; strictly positive
    quantity_received: String,      // decimal text; strictly positive, not above quantity_sent
    exchange_rate: Option<i64>,  // micros, sending → receiving account currency; None = the stored rate of the date (TRF-022)
    note: Option<String>,
}

// A transfer read as one from its parts (TRF-060).
struct TransferView {
    transfer_id: String,
    from_account_id: String,     // the transfer out's account
    to_account_id: String,       // the transfer in's account
    asset_id: String,            // a cash transfer's: the sending account's Cash Asset (TRF-077)
    date: String,                // the transfer in's
    quantity_sent: String,          // decimal text: the transfer out's quantity plus its fee in kind's; a cash transfer's: the cash sent
    quantity_received: String,      // decimal text: the transfer in's; a cash transfer's: the cash received
    cost: i64,                   // micro-units, sending account's currency: the transfer out's total amount
    exchange_rate: i64,          // micros: the transfer in's
    note: Option<String>,        // the transfer in's
}

// Cash moved between two accounts (TRF-071).
struct CashTransferDTO {
    from_account_id: String,
    to_account_id: String,       // another account of the same profile (TRF-071)
    date: String,                // ISO date YYYY-MM-DD; TRX-020 bounds
    amount_micros: i64,          // micro-units, sending account's currency; strictly positive
    exchange_rate: Option<i64>,  // micros, sending → receiving account currency; None = the stored rate of the date (TRF-072)
    note: Option<String>,        // carried by both sides; None = no note
}

// The corrected fields of a cash transfer (TRF-074); its accounts are fixed.
struct CorrectCashTransferDTO {
    transfer_id: String,
    date: String,                // ISO date YYYY-MM-DD; TRX-020 bounds
    amount_micros: i64,          // micro-units, sending account's currency; strictly positive
    exchange_rate: Option<i64>,  // None takes the stored rate of the date again
    note: Option<String>,        // None clears the note
}

// What a cash transfer, or its correction, would give the receiving account (TRF-072B).
struct CashTransferPreview {
    amount_received_micros: i64, // micro-units, receiving account's currency
    exchange_rate: i64,          // micros: the rate used — the one given, else the stored rate of the date; one within a currency
}

// The corrected fields of a transfer (TRF-030); its accounts and asset are fixed.
struct CorrectTransferDTO {
    transfer_id: String,
    date: String,
    quantity_sent: String,
    quantity_received: String,
    exchange_rate: Option<i64>,  // None takes the stored rate of the date again
    note: Option<String>,
}

// Parameters for recording or previewing a share exchange (SHX-010, SHX-011, SHX-052).
struct ShareExchangeDTO {
    account_id: String,
    asset_given_id: String,
    asset_received_id: String,          // another asset (SHX-010)
    date: String,                       // ISO date YYYY-MM-DD; TRX-020 bounds
    quantity_given: String,             // decimal text; strictly positive
    quantity_received: String,          // decimal text; strictly positive; with a fraction, those delivered, zero or more (FRA-024A)
    cash_paid: Option<i64>,             // micros, the given asset's currency; None = no cash part
    cash_rate: Option<i64>,             // micros, to the account's currency; None = one within a currency
    value_received: Option<i64>,        // micros per share received, its currency; None = the price recorded on the date (SHX-011A)
    value_rate: Option<i64>,            // micros, to the account's currency; None = one within a currency, else the stored rate of the date
    note: Option<String>,
    spin_off: bool,                     // SHX-010B — a spin-off: the original kept; quantity_given empty or "0", else refused
    spin_off_percentage: Option<i64>,   // millionths of a percent, above 0, at most 100 %, at most four decimals; None moves nothing; refused without spin_off (SHX-010B)
    fraction: Option<FractionPartDTO>,  // FRA-024 — the fraction of the shares received sold for cash; quantity_received is then those delivered (FRA-024A); None without
}

// The corrected fields of a share exchange (SHX-030); its account and assets are fixed.
struct CorrectShareExchangeDTO {
    share_exchange_id: String,
    date: String,
    quantity_given: String,
    quantity_received: String,
    cash_paid: Option<i64>,             // None takes the cash part away
    cash_rate: Option<i64>, // micros, to the account's currency; None = one within a currency
    value_received: Option<i64>,        // None takes the price recorded on the date again
    value_rate: Option<i64>, // micros, to the account's currency; None = one within a currency, else the stored rate of the date
    note: Option<String>,
    spin_off: bool,                     // SHX-030B — the exchange's kind, which a correction keeps
    spin_off_percentage: Option<i64>,   // SHX-030A — set, changed, or None to remove it
}

// A share exchange read as one from its parts (SHX-050), or as it would be recorded (SHX-052).
struct ShareExchangeView {
    share_exchange_id: String,          // a preview's is made for it and never stored: no command takes it
    account_id: String,
    asset_given_id: String,
    asset_received_id: String,
    date: String,
    quantity_given: String,             // decimal text
    quantity_received: String,          // decimal text
    cost_given: i64,                    // micro-units, account currency: the cost given up
    cost_received: i64,                 // micro-units: the cost the shares received keep
    cash_paid: Option<i64>, // micros, the given asset's currency; None without a cash part
    cash_rate: Option<i64>, // micros, the rate used; None without a cash part
    cash_credited: Option<i64>,         // micro-units, account currency; None without a cash part
    cash_share: Option<i64>, // micro-units: the cash part's share of the cost given up (SHX-021); None without a cash part
    cash_realized: Option<i64>,         // micro-units: the cash part's realized result (SHX-021); None without a cash part
    value_received: Option<i64>, // micros per share received, its currency; the value used; None: no value (SHX-011A)
    value_rate: i64, // micros, the rate used
    note: Option<String>,
    spin_off: bool,                     // SHX-052A — a spin-off: quantity_given "0"; a correction sends it back as CorrectShareExchangeDTO.spin_off
    spin_off_percentage: Option<i64>,   // SHX-052A — a spin-off's percentage; None on an exchange that gives up shares and on a spin-off given none
    fraction: Option<FractionView>,     // FRA-025 — in a preview, the Fraction recorded with it; None when read (SHX-050)
}

// The corrected fields of a write-off (WOF-030); its asset is fixed.
struct CorrectWriteOffDTO {
    account_id: String,
    transaction_id: String, // a write-off of the account
    date: String,           // ISO date YYYY-MM-DD (WOF-011)
    quantity: String,          // decimal text; strictly positive (WOF-011)
    reason: WriteOffReason,
    note: Option<String>,
}
```

```rust
enum TransactionType {
    Purchase,
    Sell,
    OpeningBalance,  // TRX-042
    Deposit,         // CSH-022 — cash inflow
    Withdrawal,      // CSH-032 — cash outflow
    Dividend,        // DIV-023 — cash income; attributed to the paying asset, credits cash
    FreeShares,      // FSD-022 — zero-cost quantity event; attributed to the distributing asset, no cash leg
    ManagementFee,   // FEE-022 — quantity-reducing fee; attributed to the charged asset, no cash leg
    Split,           // SPL-010 — rescales the position; the micro-scaled factor is in split_factor, quantity gives it as decimal text (TRX-024A), no money moves
    Interest,        // INT-024 — interest credited at zero cost: quantity rises, cost basis unchanged; on the cash line it credits the balance (INT-023)
    WriteOff,        // WOF-020 — a quantity leaving without proceeds at its cost under the account's method (CBM-022); no cash leg, realized P&L = −cost taken out (WOF-021)
    TransferOut,     // TRF-020 — the sending side: leaves at its cost under the account's method (CBM-022), total_amount the cost moved; no cash leg, nothing realized
    TransferIn,      // TRF-020 — the receiving side: enters at the cost moved, converted (TRF-022); exchange_rate the rate used
    ShareExchangeGiven,    // SHX-020 — the given side of a share exchange: leaves at its cost (CBM-022), total_amount the cost given up, exchange_rate one; no cash leg, nothing realized. On a spin-off (SHX-020A): quantity "0", unit_price 0, total_amount the cost moved
    ShareExchangeReceived, // SHX-022 — the received side: enters at the cost given up less the cash part's share; exchange_rate the rate of the value of the shares received
    ShareExchangeCash,     // SHX-021 — the cash part, on the asset given up: no quantity, unit_price the cash paid in the given asset's currency, exchange_rate its rate to the account's, total_amount the cash credited, realized_pnl its result
    Fraction,              // FRA-020 / FRA-021 — a fraction of a share sold for cash after its operation: leaves at its cost as a sale's quantity, total_amount the cash credited (account currency, rate one, no fees), realized_pnl the rest
    AccountFee,            // AFE-020 — a charge taken from the account's cash: a cost, no money taken out (AFE-050)
}

// WOF entity — why a write-off's quantity left. Carried only by a WriteOff transaction.
enum WriteOffReason {
    NetworkFee,      // a fee paid in the asset itself
    Dust,            // a remainder too small to use
    Lost,            // sent away or lost for good; also kept apart as the holding's lost amount (WOF-022)
    Other,           // any other reason; the note says which
}

// Returned by buy_holding, sell_holding, correct_transaction, open_holding, record_deposit,
// record_withdrawal, record_account_fee, record_transfer, correct_transfer, and get_transactions.
//
// For Deposit/Withdrawal/AccountFee: asset_id is always the Cash Asset for account.currency;
// quantity is total_amount as decimal text; unit_price == 1_000_000 (cash is its own unit); exchange_rate ==
// 1_000_000; fees == 0 (v1); realized_pnl is None.
// For Dividend (DIV-023): asset_id is the PAYING asset (not the Cash Asset); total_amount is the
// account-currency cash credited; exchange_rate is the asset→account rate (DIV-022); fees == 0;
// realized_pnl is None (income, not a capital gain — DIV-024). quantity gives the net amount
// (TRX-024A); unit_price carries no business meaning (fixed convention).
// For FreeShares (FSD-022): asset_id is the DISTRIBUTING asset; quantity is the distributed
// shares; unit_price == 0, exchange_rate == 1_000_000, fees == 0, total_amount == 0 (no money
// moved — FSD-023); realized_pnl is None.
// For TransferOut / TransferIn (TRF-022): unit_price and total_amount are in the side's ACCOUNT
// currency (the cost moved, rounded down); exchange_rate is 1_000_000 on the transfer out and the
// sending → receiving account rate on the transfer in; fees == 0; realized_pnl is None.
// For ShareExchangeGiven / ShareExchangeReceived (SHX-020, SHX-022): unit_price and total_amount
// are in the ACCOUNT currency (the cost per unit and the cost, rounded down), realized_pnl is None.
// On a spin-off's given side (SHX-020A) quantity gives "0", unit_price 0 and total_amount the cost moved.
// For ShareExchangeCash (SHX-021): quantity gives 0, unit_price is the cash paid in the GIVEN
// asset's currency, total_amount the cash credited. fees == 0 on every part.
struct Transaction {
    id: String,
    account_id: String,
    asset_id: String,
    transaction_type: TransactionType,
    date: String,                   // ISO date YYYY-MM-DD
    quantity: String,                  // decimal text (TRX-024B)
    unit_price: i64,                // micro-units, asset currency (TRX-021)
    exchange_rate: i64,             // micro-units, asset→account rate (TRX-021)
    fees: i64,                      // micro-units, account currency
    total_amount: i64,              // micro-units, account currency — computed by backend (TRX-026, SEL-023)
    realized_pnl: Option<i64>,      // micros; Some for Sell, Fraction, WriteOff and ShareExchangeCash (SEL-024, FRA-021, WOF-021, SHX-021); None for Purchase/OpeningBalance
    note: Option<String>,           // optional user comment; None when absent
    created_at: String,             // ISO 8601 timestamp; chronological tie-breaking (TRX-036, SEL-024)
    write_off_reason: Option<WriteOffReason>, // WOF entity — Some on a WriteOff only; a WriteOff stores unit_price 0, exchange_rate 1_000_000, fees 0, total_amount 0
    transfer_id: Option<String>,    // TRF entity — Some on the parts of a transfer only: its two sides and its fee in kind
    added_deposit: bool,            // IMP-051, IMP-051A — true on a deposit an import added before a purchase; kept by a correction
    split_factor: Option<i64>,      // SPL-010 — micros; a split's factor; None on every other type
    dividend_amount: Option<i64>,   // DIV-023 — micros, in the currency it was entered in; a dividend's net amount; None on every other type
    share_exchange_id: Option<String>, // SHX-050 — the share exchange this is a part of; None on every other transaction
    value_received: Option<i64>,    // SHX-011 — on a received side, the value of one share received, in the received asset's currency (micros), its rate the side's exchange_rate (1_000_000 without a value), or None when the exchange carries none; None on every other transaction
    spin_off_percentage: Option<i64>, // SHX-010B — on a spin-off's given side, the percentage of the original's cost moved, in millionths of a percent; None on every other transaction and on a spin-off given none
    operation_group_id: Option<String>, // FRA-012 / FRA-024 — the operation group the line is in; None: in no group
}
```

```rust
// Active position — quantity > 0 (ACD-020); the Cash Holding at any quantity, live or as of a date (CSH-090)
struct HoldingDetail {
    asset_id: String,
    asset_name: String,
    asset_reference: String,
    quantity: String,                      // decimal text, above zero except the Cash Holding (CSH-097)
    average_price: i64,                 // micros, VWAP or the lots' under FIFO (CBM-027)
    cost_basis: i64,                    // micros, quantity × average_price (ACD-023)
    realized_pnl: i64,                  // micros, cumulative from partial sells and write-offs; 0 if none (SEL-042, WOF-021)
    realized_lost: i64,                 // micros, ≤ 0 — the part of realized_pnl from write-offs whose reason is Lost (WOF-022); 0 for cash; in a read with a date, the Lost write-offs dated on or before it
    asset_currency: String,             // ISO 4217 code of the asset's native currency (MKT-023)
    current_price: Option<i64>,         // micros in asset currency; None when no price ever recorded (MKT-031)
    current_price_date: Option<String>, // ISO date of the price observation; None when current_price is None (MKT-031)
    unrealized_pnl: Option<i64>,        // micros in account currency; None on currency mismatch or no price; 0 (not None) when price == avg_price (MKT-033/034)
    performance_pct: Option<i64>,       // micros (5.25% = 5_250_000); None when unrealized_pnl is None or cost_basis = 0; 0 (not None) when unrealized_pnl is 0 (MKT-035)
    dividends_received: i64,            // micros, account currency; sum of dividend cash for this (account, asset); 0 when none; always computable (DIV-070)
    total_return_pct: Option<i64>,      // micros; (unrealized_pnl + dividends_received) × 100 / cost_basis; None under the same conditions as performance_pct (DIV-071)
    management_fees: i64,               // micros, account currency; cumulative fee value (Σ removed_qty × price_as_of(date)) for this (account, asset); 0 when none (FEE-052)
    market_value: Option<i64>,          // micros, account currency; the holding's contribution to total_global_value; with no recorded price, its cost basis (PRF-022A); None for a foreign holding with a recorded price and no usable rate (ACD-052B)
    current_value: Option<i64>,         // micros, asset currency; current_price × quantity; with no recorded price, the holding's cost basis when the asset is in the account's currency (PRF-022A), None otherwise (MKT-143)
    weight_pct: Option<i64>,            // micro-percent; market_value × 100 / total_global_value; None when market_value is None or the Global Value is not positive (ACD-052)
    current_price_source: Option<AssetPriceSource>, // where current_price comes from (asset contract); None when there is no price (MKT-142)
    price_outdated: bool,                      // the latest price is outdated for the asset (MKT-205); false without a price, for cash and in a read with a date (MKT-206)
    unrecorded_splits: Vec<UnrecordedSplit>,   // the reported splits the account held through without recording a split or free shares and that carry no split mark there, oldest first (MKT-231, MKT-235); empty for cash and in a read with a date, today included (MKT-206); a closed position (ClosedHoldingDetail) carries none
    marked_splits: Vec<UnrecordedSplit>,       // the reported splits that carry a split mark in the account and would be unrecorded without it (MKT-231), oldest first (MKT-235); empty for cash and in a read with a date, today included (MKT-206); a closed position (ClosedHoldingDetail) carries none
    fx_rate_date: Option<String>,       // ISO date of the rate that converted a foreign holding; None for a same-currency holding, cash, or when no rate is usable (FXR-090)
    fee_rate_percent_micros: Option<i64>, // annual rate of the active fee schedule of this pair, micro-percent; None without one, and always in the as-of view (FEE-074)
    period_performance: HoldingPeriodPerformance, // windowed position returns ending today (ACD-054–057)
    note_text: Option<String>,          // the holding note of this pair; None without one, and always in the as-of view (HNO-040)
    note_threshold_price: Option<i64>,  // the note's alarm threshold, micros, asset currency (HNO-031)
    note_threshold_direction: Option<ThresholdDirection>, // HNO-030
    note_alarm_triggered: bool,         // computed from current_price on every live read; false without a note, an alarm or a price (HNO-030)
}

// MKT-231 — a reported split (MKT-230) the account held through without recording a split or free shares. Read model.
struct UnrecordedSplit {
    date: String,   // the reported split's date, ISO yyyy-mm-dd
    new: i64,       // new shares of its split factor (SPL-062)
    old: i64,       // old shares of its split factor (SPL-062)
}

// Simple Dietz returns of one position over standard windows ending today, micro-percent; every
// field None for the cash row and in the as-of view (ACD-054–057)
struct HoldingPeriodPerformance {
    ytd: Option<i64>,         // since the prior 31 December
    one_year: Option<i64>,
    two_years: Option<i64>,
    five_years: Option<i64>,
    ten_years: Option<i64>,
}

// Closed position — quantity = 0 (ACD-044)
struct ClosedHoldingDetail {
    asset_id: String,
    asset_name: String,
    asset_reference: String,
    realized_pnl: i64,      // micros, total gain/loss for this position (ACD-045)
    dividends_received: i64, // micros, dividends received over the life of the position (DIV-073)
    last_sold_date: String, // ISO date "YYYY-MM-DD"; non-optional in this DTO (ACD-043)
}

// Top-level response for get_account_details
struct AccountDetailsResponse {
    account_name: String,
    holdings: Vec<HoldingDetail>,              // active (quantity > 0), and the Cash Holding whatever its quantity, live or as of a date (CSH-090, CSH-097); includes archived assets (ACD-020, ACD-021), by asset name then identifier (ACD-033)
    closed_holdings: Vec<ClosedHoldingDetail>, // closed, in the order of ACD-046; empty list when none
    total_holding_count: i64,                  // all holdings regardless of quantity (ACD-034)
    total_cost_basis: i64,                     // micros, sum of cost_basis across active non-cash holdings (ACD-031, CSH-093)
    total_realized_pnl: i64,                   // micros, sum of total_realized_pnl across all holdings (ACD-045)
    total_unrealized_pnl: Option<i64>,         // micros; sum across same-currency priced active holdings; None when none qualify (MKT-040)
    total_global_value: i64,                   // micros, account currency: cash_holding.quantity + Σ_h (h.quantity × latest_price(h)) over non-cash active holdings; a non-cash holding with no recorded price contributes its cost basis (PRF-022A, CSH-094)
    total_dividends_received: i64,             // micros, account currency: sum of dividend cash across all the account's dividend transactions; 0 when none (DIV-073)
    total_management_fees: i64,                // micros, account currency: sum of per-holding management_fees across the account, closed holdings included, as-of cutoff in the as-of view; 0 when none (FEE-053)
    total_net_cash_input: i64,                 // micros, account currency: deposits minus withdrawals since inception; negative when more was withdrawn (ACD-053)
    total_capital_brought_in: i64,             // micros, account currency: net cash input plus every opening balance and transfer in at its cost, less every transfer out (ACD-058)
    outdated_price_count: i64,                 // active holdings whose price is outdated (MKT-205); 0 in a read with a date (MKT-206)
}

// Row returned by get_account_summaries (ACC-021)
struct AccountSummary {
    id: String,
    name: String,
    currency: String,                          // ISO 4217 currency code; same as Account.currency
    wrapper: Option<String>,                   // identifier of the account's tax wrapper, for the list's column (ACC-046)
    holder: Option<String>,                    // whose name the account is in; None when unset (ACC-050, ACC-051)
    total_global_value: i64,                   // micros, account currency: same algorithm as AccountDetailsResponse.total_global_value (CSH-094)
    total_unrealized_pnl: Option<i64>,         // micros, account currency: account-wide unrealized P&L, same algorithm as AccountDetailsResponse.total_unrealized_pnl (MKT-040 / ACC-023); None when no holding qualifies
    ytd_performance_pct: Option<i64>,          // micro-percent: year-to-date net-of-flows performance since Jan 1, reusing PRF-034 (ACC-024); first-year accounts use an inception baseline (present, not None); None only when the Simple-Dietz denominator is 0 (PRF-032)
    outdated_price_count: i64,                 // the account's active holdings whose price is outdated (MKT-205, MKT-206)
    created_by: Option<AgentRecording>,        // the agent session that created the account; None for the owner's own (AGT-069)
    archived: bool,                            // ACC-065
}

// Response of get_account_summaries (ACC-021, ACC-027)
struct AccountSummaries {
    summaries: Vec<AccountSummary>,            // with a holder given, only its accounts (ACC-051A)
    total: PortfolioTotal,                     // every account's of the profile in use, whatever the holder (ACC-051A)
    holders: Vec<String>,                      // the holders every account of the profile in use names, whatever the holder given: each once with case ignored, written as the first account naming it writes it, by name case ignored (ACC-051, ACC-051A)
}

// Portfolio total over every account of the profile in use (ACC-027/028/029, PFL-050)
struct PortfolioTotal {
    total_global_value: i64,                   // micros, reference currency: Σ account Global Value converted at the read date's rate
    total_unrealized_pnl: Option<i64>,         // micros, reference currency: Σ account Unrealized P&L converted; None when no convertible account carries one (ACC-029)
    currency: String,                          // the reference currency (GPF-011)
    incomplete: bool,                          // an account with no usable rate to the reference currency (FXR-034) held a non-zero Global Value or Unrealized P&L, which the total leaves out (ACC-028)
    outdated_price_count: i64,                 // active holdings whose price is outdated, over every account of the profile in use (MKT-206, PFL-050)
}
```

```rust
// Net-of-flows performance for one period; Simple Dietz percentage (PRF-031, PRF-032)
struct PerformanceMetric {
    gain: i64,          // micros, account currency
    pct: Option<i64>,   // micro-percent (8.00% = 8_000_000); None when the Dietz denominator is not positive (PRF-032)
}

// One calendar period row — a month or a year (PRF-020, PRF-040)
struct PerformancePeriod {
    year: i32,
    month: Option<u8>,                              // Some(1..=12) for month rows; None for year rows (PRF-011)
    end_value: i64,                                 // micros, account currency; Global Value at period end, a holding with no recorded price at its cost basis (PRF-020, PRF-022A)
    previous_value: i64,                            // Global Value at the previous period end; 0 for the first period (PRF-074)
    cash_flow: i64,                                 // deposits minus withdrawals within the period (PRF-070); asset-scoped rows: purchases minus sales (PRF-084)
    asset_flow: i64,                                // in-kind entries and exits within the period: opening balances and transfers at entry-date market value, typed cost when unpriced (PRF-071, PRF-086); transfers excluded in the all-accounts read (TRF-028)
    dividends: i64,                                 // dividend income within the period (PRF-072)
    pnl: i64,                                       // realized gains, price movement, free shares and interest, less Account Fees (AFE-050): end_value − previous_value − the three flows (PRF-073); asset-scoped rows leave dividends out (PRF-084)
    period_over_period: Option<PerformanceMetric>,  // None when no preceding period exists (PRF-033, PRF-042)
    year_to_date: Option<PerformanceMetric>,        // None for year rows (PRF-037); always Some for month rows — inception-year months use baseline 0, equal to since-inception (PRF-034)
    since_inception: Option<PerformanceMetric>,     // measured from net invested; inception baseline value 0 (PRF-035)
    annualized_yield: Option<PerformanceMetric>,    // year rows only: the since-inception return per year; None for month rows
}

// Top-level response for get_account_performance — recomputed on read (ADR-013)
struct AccountPerformanceResponse {
    account_name: String,
    currency: String,                   // account's own ISO 4217 currency
    yearly: Vec<PerformancePeriod>,     // one per year, most-recent first (PRF-041); month is None
    monthly: Vec<PerformancePeriod>,    // one per month over the full span, most-recent first (PRF-013, PRF-015)
    lifetime_unavailable: Option<LifetimeUnavailable>, // why a since-inception percentage is absent; None when all are present (PRF-087)
}

// PRF-087 — serde tag "reason"
enum LifetimeUnavailable {
    ZeroCostOpeningBalance { account_id: String, asset_id: String, date: String }, // earliest zero-cost opening balance in scope; date YYYY-MM-DD
    NoInvestedCapital,
}
```

```rust
// Recurring-fee cadence (FEE-034). periods_per_year: Monthly 12, Quarterly 4, Annually 1.
enum FeeFrequency {
    Monthly,
    Quarterly,
    Annually,
}

// One-off management fee (FEE-020/022). `asset_id` is the CHARGED asset (active, non-cash holding).
// Exactly one of `percent_micros` / `resulting_quantity` (FEE-021): the backend removes
// floor(holding_as_of(date) × percent), or exactly holding_as_of(date) − resulting quantity (FEE-028).
struct ManagementFeeDTO {
    account_id: String,
    asset_id: String,
    date: String,                            // ISO date YYYY-MM-DD; same TRX-020 / FEE-021 bounds as buy/sell
    percent_micros: Option<i64>,             // micro-percent of the holding (1% = 1_000_000); strictly positive, ≤ 100_000_000 (FEE-021)
    resulting_quantity: Option<String>,  // decimal text: quantity held after the fee, as of `date`; ≥ 0 and below the held quantity (FEE-028)
    note: Option<String>,
}

// What a fee entered by its resulting quantity removes (FEE-029). Quantities as decimal text; percent in micro-percent, floored.
struct ManagementFeeRemoval {
    held_quantity: String,
    removed_quantity: String,
    percent_micros: i64,
}

// Recurring per-(account, asset) fee schedule (FEE-030). `annual_rate_percent_micros` scaled to
// `frequency` per period (FEE-041). `last_applied_period` is the boundary date of the most recent
// generated deduction — the catch-up cursor (FEE-043); None until the first deduction is generated.
struct FeeSchedule {
    id: String,
    account_id: String,
    asset_id: String,
    annual_rate_percent_micros: i64,     // micro-percent per year (0.20% = 200_000); strictly positive and strictly below 100_000_000 (FEE-032)
    frequency: FeeFrequency,
    start_date: String,                  // a calendar date YYYY-MM-DD, checked (FEE-032); immutable after creation (FEE-060)
    end_date: Option<String>,            // a calendar date YYYY-MM-DD, checked (FEE-032); None = open-ended (FEE-045)
    active: bool,                        // false while paused — no deductions generated (FEE-061)
    last_applied_period: Option<String>, // ISO date of last generated period boundary; None initially (FEE-043). A record of its own, exposed here as a derived read field
}

// What an annual rate takes each period at a frequency, and whether it is unusually low
// (FEE-035/036). Informative: what a period removes stays FEE-041's.
struct PeriodFeeRate {
    rate_percent_micros: i64,                     // the annual rate ÷ the periods of a year, floored at a micro-percent (FEE-035)
    unusually_low: bool,                          // the annual rate is below 100_000 (0.1 %), whatever the frequency (FEE-036)
    annual_rate_if_period_percent_micros: Option<i64>, // the annual rate × the periods of a year, when unusually low and the frequency is not `Annually` (FEE-036)
}

// Interest credited at zero cost (INT-020). `asset_id` is a held non-cash asset that bears interest,
// or the account's Cash Asset (INT-011/012/023). Exactly one of the two amounts (INT-021).
struct RecordInterestDTO {
    account_id: String,
    asset_id: String,
    date: String,                    // ISO date YYYY-MM-DD (INT-021)
    percent_micros: Option<i64>,     // micro-percent of the holding; strictly positive, at most 100_000_000 (INT-021/022)
    quantity: Option<String>,    // credited quantity, decimal text; strictly positive (INT-021)
    note: Option<String>,
}

// The note of one (account, asset) pair, with its optional price alarm (HNO-010).
struct HoldingNote {
    account_id: String,
    asset_id: String,
    text: String,                                  // trimmed, 1 to 500 characters (HNO-011)
    threshold_price: Option<i64>,                  // micros, asset currency: a nominal share price (HNO-031)
    threshold_direction: Option<ThresholdDirection>, // both alarm fields or neither (HNO-011)
}

// Which side of the threshold triggers the alarm (HNO-030).
enum ThresholdDirection {
    Below,
    Above,
}

// Create or fully replace the note of a pair (HNO-020).
struct UpsertHoldingNoteDTO {
    account_id: String,
    asset_id: String,
    text: String,
    threshold_price: Option<i64>,
    threshold_direction: Option<ThresholdDirection>,
}

struct DeleteHoldingNoteDTO {
    account_id: String,
    asset_id: String,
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

```rust
// Transaction draft (TRX-062) — checked without writing
enum DraftKind { Purchase, Sell, Dividend }  // Dividend: a recorded dividend being corrected (DIV-040)

struct TransactionDraft {         // serde: deny_unknown_fields
    kind: DraftKind,
    account_id: String,           // "" = not chosen yet
    asset_id: String,             // "" = not chosen yet
    date: String,                 // ISO date; "" = not entered yet
    quantity: String,                // decimal text, "0" until entered; a dividend's draft carries its amount, six decimals
    entered: EnteredAmount,
    correcting: Option<String>,   // the transaction being corrected; a corrected sale skips the oversell check (SEL-030)
}

enum EnteredAmount {              // serde tag "mode"
    UnitPrice { unit_price: i64, exchange_rate: i64, fees: i64 },  // total computed (TRX-026 / SEL-023)
    Total { total: i64, exchange_rate: i64, fees: i64 },           // unit price derived (TRX-060 / SEL-050)
}

struct TransactionPreview { unit_price: i64, total_amount: i64, realized_pnl: Option<i64> }  // what recording would store; realized_pnl: the gain a new sale would realize (TDI-030), None for a purchase or a sale being corrected (TDI-031)
struct OpeningBalanceDraft { account_id: String, asset_id: String, date: String, quantity: String, total_cost: Option<i64> }  // account, asset, date empty and None: not filled yet; quantity "0" until entered (TRX-066)
struct OpeningBalancePreview { zero_cost: bool }  // TRX-065: warn, never block
struct RecordSplitDTO { account_id: String, asset_id: String, date: String, factor: i64, note: Option<String>, fraction: Option<FractionPartDTO> }  // factor: micros (2 for 1 → 2_000_000), strictly positive and ≠ 1_000_000 (SPL-011); fraction: FRA-024, recorded with the split in one group, None without
enum SplitSize { Ratio { new: Option<i64>, old: Option<i64> }, Factor { factor: i64 } }  // serde tag "mode", deny_unknown_fields; new/old: whole counts, None: not typed yet (SPL-061); factor: micros
struct StockSplitDraft { account_id: String, asset_id: String, date: String, size: SplitSize, correcting: Option<String> }  // SPL-062/063; deny_unknown_fields
struct StockSplitPosition { old_quantity: String, old_average_price: i64, new_quantity: String, new_average_price: i64 }  // the position on the split's date, before and after (SPL-020)
struct StockSplitPreview { factor: i64, position: Option<StockSplitPosition>, price_after_split: Option<i64> }  // position None for a correction; price None when the asset has no price before the split's date or prices cannot be read (SPL-040)

enum TransactionDraftTask { AccountMissing, AssetMissing, DateMissing, TotalCostMissing }  // serde tag "code"
// TransactionDraftError = AccountError | TransactionDraftTask  (untagged; each variant carries its own "code")
```

```rust
// Account journal (TXL-060)
struct JournalFilter {                      // deny_unknown_fields; every field optional
    asset_id: Option<String>,
    transaction_type: Option<TransactionType>,
    amount_min: Option<i64>,                // inclusive, compares total_amount
    amount_max: Option<i64>,                // inclusive
    newest_first: bool,                     // oldest first when false
}
struct JournalRow {
    transaction: Transaction,
    cash_out: Option<i64>,
    cash_in: Option<i64>,
    cash_balance: i64,
    recorded_by: Option<AgentRecording>,    // None for the owner's own (AGT-045)
    transfer_account_id: Option<String>,    // a part of a transfer: the transfer's other account; None otherwise, and for a part left alone (TRF-062)
    share_exchange_asset_id: Option<String>, // a part of a share exchange: the asset on its other side; None otherwise (SHX-050)
    share_exchange_spin_off: bool,  // SHX-052A — true on both parts of a spin-off; false otherwise
    operation: Option<JournalOperation>, // FRA-052 — the operation a line shares with other lines of its account; None for a line in no group or alone in its group
}
// FRA-052 — an operation group's lines, named by its first line oldest first (date, then order entered), whatever newest_first.
struct JournalOperation {
    lines: u32,                     // how many lines of the account carry its group, whatever the filter
    transaction_type: TransactionType,
    asset_id: String,
    date: String,
    spin_off: bool,                 // FRA-052 — its oldest line is a part of a spin-off (SHX-052A)
}
struct AgentRecording {
    agent: String,              // the agent's name, cleaned (AGT-037)
    session: String,            // the key of the session that recorded it: a UUID, not `AgentSession.id`
    session_started_at: String, // RFC 3339, the recording computer's time
}
struct AccountJournal {
    rows: Vec<JournalRow>,                  // oldest first (date, then order entered), or newest first
    asset_ids: Vec<String>,                 // first appearance, whole account
    transaction_types: Vec<TransactionType>, // first appearance, whole account
    has_transactions: bool,                 // whatever the filter
}
```

---

## Events

### Published

| Event                | Payload | Rule                                                                                                                   |
| -------------------- | ------- | ---------------------------------------------------------------------------------------------------------------------- |
| `AccountUpdated`     | —       | ACC-022, CBM-030, PFL-034, ACC-050                                                                                     |
| `TransactionUpdated` | —       | TRX-037, DIV-026, FSD-026, FEE-026, AGT-044, AGT-045, TRF-029, TRF-072A, IMP-050A, CBM-030, SHX-029, SHX-029A, FRA-023 |
| `FeeScheduleUpdated` | —       | FEE-064                                                                                                                |
| `HoldingNoteUpdated` | —       | HNO-020, HNO-021                                                                                                       |
| `ProfileUpdated`     | —       | PFL-034                                                                                                                |

### Subscribed (frontend re-fetch triggers)

| Event                 | Payload | Rule                                                                                 |
| --------------------- | ------- | ------------------------------------------------------------------------------------ |
| `AccountUpdated`      | —       | ACC-021, PRF-060                                                                     |
| `TransactionUpdated`  | —       | ACD-039, ACC-021, PRF-060, FEE-026                                                   |
| `AssetUpdated`        | —       | ACD-040                                                                              |
| `AssetPriceUpdated`   | —       | MKT-036, PRF-060                                                                     |
| `CurrencyRateUpdated` | —       | FXR-037, ACC-033                                                                     |
| `FeeScheduleUpdated`  | —       | FEE-064 (Account Details re-fetch)                                                   |
| `HoldingNoteUpdated`  | —       | HNO-043 (Account Details re-fetch)                                                   |
| `CurrencyPairUpdated` | —       | FXR-056 (Account Details re-fetch — a removed pair takes its rates with it), ACC-033 |

---

## Changelog

- 2026-12-22 — #1263: the account, asset and profile use cases sit under `use_cases/portfolio/`; the paths of their notes follow. No signature changed.
- 2026-12-20 — #1064 (FEE-032): `create_fee_schedule` and `update_fee_schedule` refuse a date not written YYYY-MM-DD with `InvalidDate`. No signature changed.
- 2026-12-20 — #1226 (AFE-010 to AFE-051): `record_account_fee` and `AccountFeeDTO`; `TransactionType` gains `AccountFee`, corrected with `correct_transaction` and removed with `cancel_transaction` as a withdrawal.
- 2026-12-20 — #1224 (PRF-040A, PRF-081): the rows of `get_account_performance`, and of `get_global_performance` with an `account_id`, end at an archived account's latest transaction. No signature changed.
- 2026-12-20 — #1223 (ACC-060 to ACC-065, PFL-023, PFL-040): `archive_account` and `unarchive_account`; `AccountError` gains `ArchivedAccount`, `AccountNotEmpty`, `NameOfArchivedAccount` and `ProfileHoldsArchivedAccounts`; `Account` and `AccountSummary` gain `archived`, `ProfileSummary` gains `archived_account_count`.
- 2026-12-19 — #1197: `cancel_transfer` leaves the window, which removes a transfer with `cancel_transaction`.
- 2026-12-19 — #876 (FEE-035, FEE-036): `get_period_fee_rate` and `PeriodFeeRate`.
- 2026-12-19 — #878 (MKT-235 to MKT-238): `add_split_mark` and `remove_split_mark`; `HoldingDetail.marked_splits`; a split that carries a split mark leaves `HoldingDetail.unrecorded_splits`; `delete_account` deletes the account's split marks with it (ACC-006A).
- 2026-12-12 — #1080: the rules of multi-device sync leave this contract. No signature changed.
- 2026-12-12 — #1078: `apply_due_fee_deductions` no longer runs a launch sync first.
- 2026-12-12 — #1077: sync leaves the window — `HoldingDetail.inconsistency`, `AccountSummary.has_inconsistent_holding` and the `SyncCompleted` event are removed.
- 2026-12-11 — #1075 (ACC-040, ACC-045, ACD-033, ACD-046, ADR-027): `WrapperLists.countries` and `WrapperLists.offered` come by country code, the form ordering them; holdings and closed holdings come by asset name, then asset identifier. No command or type changed.
- 2026-12-06 — #505 (ACC-041A, ACC-041E): `get_wrapper_lists` reads the portfolio's country, a setting the `currency` context keeps, and may answer `DatabaseError`; `get_implied_cost_basis` reads it too and stays infallible (France when it cannot be read). `WrapperLists.portfolio_country` is the one set, France until then.
- 2026-12-05 — #619 (TRF-072B): `preview_cash_transfer` and `preview_cash_transfer_correction` (`CashTransferPreview`).
- 2026-12-05 — #619 (TRF-070 to TRF-077): `record_cash_transfer` (`CashTransferDTO`) and `correct_cash_transfer` (`CorrectCashTransferDTO`); `cancel_transfer` may answer `InsufficientCash`; `TransferView` reads a cash transfer, its quantities at the cash scale.
- 2026-12-05 — #993 (FRA-013A to FRA-013C, FRA-025A): `FractionDTO` gains `operation_id`; `preview_fraction` (`FractionView`) and `get_fraction_operations`; `AccountError` gains `FractionGroupAndOperation`, `FractionOperationNotFound`, `FractionOperationOfAnotherAccount`, `FractionOperationOfAnotherAsset` and `FractionOperationOfAnotherType`.
- 2026-11-30 — #525 (FRA-052, SHX-052A, FRA-024A): `JournalOperation` gains `spin_off`; `FractionView` gains `brought_in`. No command changed.
- 2026-11-29 — #525 (FRA-052): `JournalRow` gains `operation` (`JournalOperation`). No command changed.
- 2026-11-29 — #525 (FRA-013, FRA-024 to FRA-025, FRA-031): `FreeSharesDTO`, `RecordSplitDTO` and `ShareExchangeDTO` gain `fraction` (`FractionPartDTO`), recorded with the operation in one group; `preview_free_shares_fraction` and `preview_split_fraction` (`FractionView`); `ShareExchangeView` gains `fraction`; `AccountError` gains `FractionBeforeItsOperation`. A corrected exchange keeps its group.
- 2026-11-29 — #525 (FRA-010 to FRA-051 but FRA-024, the group's recording, next PR): `record_fraction` (`FractionDTO`) and `remove_operation_group`; `TransactionType` gains `Fraction`, `Transaction` gains `operation_group_id`; `AccountError` gains `FractionNotBelowOneShare`, `FractionWithFeesOrRate` and `OperationGroupNotFound`. Data format version 23 (SYN-038).
- 2026-11-29 — #524 (SHX-010B to SHX-053): a spin-off — `ShareExchangeDTO` and `CorrectShareExchangeDTO` gain `spin_off` and `spin_off_percentage`, `ShareExchangeView` gains `spin_off` and `spin_off_percentage`, `Transaction` gains `spin_off_percentage`; `AccountError` gains `SpinOffPercentageOutOfRange`, `SpinOffWithCash`, `SpinOffWithQuantityGiven`, `SpinOffPercentageWithoutSpinOff` and `ShareExchangeKindChanged`. Data format version 22 (SYN-038). `JournalRow` gains `share_exchange_spin_off`, true on both parts of a spin-off (SHX-052A).
- 2026-11-29 — #521 (SHX-010, SHX-030, SHX-040, SHX-050, SHX-052): `record_share_exchange`, `preview_share_exchange` (`ShareExchangeDTO`), `correct_share_exchange` (`CorrectShareExchangeDTO`) and `get_share_exchange`, all `ShareExchangeError`; `ShareExchangeView` is returned to the window.
- 2026-11-29 — #411 (ACC-006A): `delete_account` deletes the account and everything it holds together, none of it on a failure midway; its signature and errors are unchanged.
- 2026-11-28 — #779 (SYN-034, SPL-011): a split's factor past a trillion is refused with `AmountOutOfRange` (`validate_stock_split_draft`, `record_split`, `correct_transaction`); any write whose replay computes a figure past the limit is refused with `AmountOutOfRange` or `UnitPriceOutOfRange`, whatever its row lists (the note beside CFR-042's); the split rows name `UnitPriceOutOfRange`.
- 2026-11-28 — #522 (SHX-011): `AccountError` gains `ShareExchangeRateWithoutValue`, a rate given for a value of the shares received the exchange does not have. No command changed.
- 2026-11-28 — #961 (SHX-050): `Transaction` gains `share_exchange_id` and `value_received`; `JournalRow` gains `share_exchange_asset_id`, the asset on a part's other side. No command changed.
- 2026-11-28 — #957 (SHX): `TransactionType` gains `ShareExchangeGiven`, `ShareExchangeReceived` and `ShareExchangeCash`; `AccountError` gains `PartOfShareExchange` (refused by `correct_transaction`), `ShareExchangeRateWithoutCash`, `ShareExchangeSameAsset`, `ShareExchangeRateNotOne`, `ShareExchangeRateMissing { from_currency, to_currency }`, `ShareExchangeValueMissing`, `ShareExchangeCashConvertsToNothing`, `ShareExchangeValueConvertsToNothing` and `ShareExchangeNotFound`. `cancel_transaction` removes the whole share exchange a part belongs to. No command added: the agent connection (#522) and the window (#521) follow. Data format version 21 (SYN-038).
- 2026-11-22 — #921: `update_account` gains `CurrencyNotChangeable` (ACC-002A, an account's currency fixed once created); the Cash Holding comments name the as-of view too (CSH-090, #911).
- 2026-11-22 — #649: `AccountDetailsResponse.total_capital_brought_in` counts a transfer in at its cost and takes a transfer out off (ACD-058, TRF-026). No command, argument or error changed.
- 2026-11-21 — #734 (DIV-022A): `AccountError` gains `DividendRateNotOne`, a dividend given a rate other than 1 while its asset and its account share a currency, refused by `record_dividend`, `correct_transaction` and the dividend draft of `validate_transaction_draft`.
- 2026-11-09 — #769 (ACC-050, ACC-051): `Account`, `CreateAccountDTO` and `AccountSummary` gain `holder`; new `set_account_holder`; `get_account_summaries` takes `holder: Option<String>` and `AccountSummaries` gains `holders`.
- 2026-11-08 — #768 (PFL-055): new `get_profile_overview` and the `ProfileOverview` / `ProfileOverviewRow` types.
- 2026-11-08 — #767 (PFL-040): `ProfileSummary` gains `removable`, so the window shows which profile may be removed without deciding it.
- 2026-11-08 — #766 (PFL-050, PFL-051): `get_accounts`, `get_account_summaries` (and its total) and `get_global_performance` without an account read the accounts of the profile in use. No signature changed. `AccountError` gains `AccountOutsideProfileInUse { account_id }` (PFL-051A, returned by the import commands).
- 2026-11-08 — #766 (PFL-012, PFL-014, PFL-021, PFL-032): `list_profiles` returns `ProfileList` (the profiles and the profile in use); new `set_profile_in_use`; `CreateAccountDTO` gains `profile_id: Option<String>` (none: the profile in use) and `add_account` returns `ProfileNotFound`; `ProfileUpdated` also signals a new profile in use (PFL-034).
- 2026-11-08 — #766 (PFL): `Account` gains `profile_id`; new `list_profiles`, `create_profile`, `rename_profile`, `remove_profile`, `move_account_to_profile` and the `Profile` / `ProfileSummary` types; `AccountError` gains `ProfileNameEmpty`, `ProfileNameAlreadyExists`, `ProfileNotFound`, `ProfileNotEmpty`, `DefaultProfileKept`, `TransferAcrossProfiles`; `NameAlreadyExists` binds within one profile (PFL-022); transfer commands refuse two profiles (PFL-033); the event `ProfileUpdated` (PFL-034).
- 2026-11-08 — #515 (CBM-011A, CBM-014, CBM-034): `CreateAccountDTO` gains `cost_basis_method: Option<CostBasisMethod>` (none: the country's); new `get_implied_cost_basis` and `get_holding_lots`, with `ImpliedCostBasis`, `HoldingLots` and `HoldingLot`.
- 2026-11-07 — #514 (CBM-010–033): `Account` gains `cost_basis_method` and the `CostBasisMethod` type; new `set_account_cost_basis_method`, which recomputes the account's history and the transfers in it feeds (CBM-030). `add_account` / `update_account` are unchanged: a new account takes its country's method (CBM-011), an update keeps it.
- 2026-11-07 — #748 (TRX-020, HNO-011, SYN-034): `AccountError` gains `AmountOutOfRange`, a price, rate, fee or total above a trillion units of money, refused by the recordings, corrections and draft checks that carry one, and by `upsert_holding_note` for its threshold.
- 2026-11-07 — #682 (PRF-076, PRF-071, PRF-073, PRF-084, GPF-040): free shares and interest leave `PerformancePeriod.asset_flow` (and cash-line interest `cash_flow`) and count in `pnl`. No command or type changed.
- 2026-11-01 — #579 (TRX-024B): every quantity crosses as decimal text, but in a CSV import's preview. `ManagementFeeDTO.resulting_quantity_micros` and `RecordInterestDTO.quantity_micros` become `resulting_quantity` and `quantity`, as does the argument of `preview_management_fee`; `Oversell { available, requested }` and `ResultingQuantityNotBelowHeld { held_quantity }` carry text; `Transaction.quantity` gives a split's factor and a dividend's amount (TRX-024A).
- 2026-11-01 — #578 (TRX-024): a non-cash quantity is stored in hundred-millionths; commands still exchange micro-units, and `AccountError` gains `QuantityOutOfRange` for one that would not fit.
- 2026-11-01 — #577 (SPL-010, DIV-023): `Transaction` gains `split_factor` and `dividend_amount`, each moved out of `quantity`, which is 0 on a split and a dividend. No command changed.
- 2026-10-25 — #502 (IMP-051): `Transaction` gains `added_deposit`, absent from a change written before data format 11 and then `false`. No command changed.
- 2026-11-14 — #774 (DIV-011, DIV-040, DIV-045): a dividend needs its asset held on its date or before it; `correct_transaction`, `cancel_transaction`, `correct_transfer` and `cancel_transfer` gain `DividendBeforeHolding`.
- 2026-11-14 — #824 (PRF-022A): `HoldingDetail.market_value` and `.current_value` carry, for a holding with no recorded price, its cost basis; `current_price` stays none. No type or command changed.
- 2026-11-14 — #825 (MKT-231): free shares within 5 days of a reported split's date also end an unrecorded split; the comments of `HoldingDetail.unrecorded_splits` and `UnrecordedSplit` say so. No type or command changed.
- 2026-10-24 — #510 (TRF): `record_transfer` (`TransferDTO`, `TransferError`), `correct_transfer` (`CorrectTransferDTO`) and `cancel_transfer`; `TransactionType` gains `TransferOut` and `TransferIn`, `Transaction` gains `transfer_id`; `AccountError` gains `TransferToSameAccount`, `TransferReceivedAboveSent`, `TransferRateMissing { from_currency, to_currency }`, `TransferRateNotOne`, `PartOfTransfer` and `TransferNotFound`. `correct_transaction` and `correct_write_off` refuse a part of a transfer; `cancel_transaction` removes the whole transfer. Data format version 9 (SYN-038).

- 2026-10-24 — #405 (ACC-004, PRF-013, GPF-014): `Account`, `CreateAccountDTO`, `UpdateAccountDTO` and `AccountSummary` lose `update_frequency`, and the `UpdateFrequency` type goes; `AccountPerformanceResponse` loses `month_view_available`, its `monthly` series always filled.
- 2026-10-24 — #386: `AccountSummary` gains `created_by: Option<AgentRecording>`, the AI agent session that created the account (AGT-069). No command or error changes.
- 2026-10-24 — #599 (WOF-033): `correct_transaction` gains `WriteOffWithoutReason` — a stored write-off without a reason is refused, never given `Other`.
- 2026-10-24 — #607 (SEL-012, SEL-021, SEL-030, SEL-032, TRX-062, WOF-030): a sale or a write-off is refused against what was held on its date — for a correction, what was held just before it, itself left out — with `ClosedPosition` or `Oversell { available, requested }`, `available` the quantity held then; `CascadingOversell` only for a later transaction left short. `sell_holding` reads the sale's date instead of today's holding; `validate_transaction_draft` records a new sale in memory, so it returns what `sell_holding` would. No type changed.
- 2026-10-19 — #551 (WOF-056): `record_write_off` (`WriteOffDTO`, `WriteOffError`) and `correct_write_off` (`CorrectWriteOffDTO`), over the AI agent connection's use case.
- 2026-10-19 — #550 (WOF): `TransactionType` gains `WriteOff`, `Transaction` gains `write_off_reason` with the new `WriteOffReason` type, `HoldingDetail` gains `realized_lost`. No command added: the window's commands and their rows come with #551, the AI agent's with #552; `correct_transaction` and `cancel_transaction` cite WOF-032 / WOF-040.
- 2026-10-19 — #529 (MKT-231): `HoldingDetail.unrecorded_splits` and the `UnrecordedSplit { date: String, new: i64, old: i64 }` type, a read model of the split factor new : old (SPL-062). No command changed.
- 2026-10-18 — TODO-091 (ACC-040, ACC-043): `WrapperLists.countries` holds every country; `offered` only the portfolio's and the listed countries; `WrapperNotAvailable` now means a wrapper the lists do not hold, any known wrapper fitting any country.
- 2026-10-18 — TODO-091 (ACC-046): `AccountSummary.wrapper`, for the accounts list; `WrapperLists` gains `countries`, `offered` and `generic`, with the new `CountryWrappers` type. No command added.
- 2026-10-18 — TODO-091 (ACC-040–044): `Account`, `CreateAccountDTO` and `UpdateAccountDTO` gain `country` and `wrapper`; `add_account` / `update_account` gain `InvalidCountry` and `WrapperNotAvailable`; new `get_wrapper_lists` and the `WrapperLists` / `Wrapper` types.
- 2026-10-18 — TODO-084: `AccountDetailsResponse.total_capital_brought_in` (ACD-058); a holding's windowed return is `None` for a window it was not held through (ACD-057). No command changed.
- 2026-10-18 — TODO-085: `HoldingDetail.price_outdated`, `AccountDetailsResponse.outdated_price_count`, `AccountSummary.outdated_price_count`, `PortfolioTotal.outdated_price_count` (MKT-205, MKT-206). No command changed.
- 2026-10-11 — TODO-059: `HoldingDetail.current_price_source` may read `Agent` (MKT-103; the enum is the asset contract's). No field or command changed.
- 2026-10-10 — DEBT-097: `RateAboveHundred` answers a schedule's rate of exactly 100 % too (FEE-032).
- 2026-10-10 — DEBT-098: the codes the code returns where a row did not list them. `sell_holding` gains `SplitCollapsesPosition`; `record_management_fee` gains `ClosedPosition` and `SplitCollapsesPosition`; `record_dividend` gains `TotalAmountNotPositive`; `validate_stock_split_draft` answers `AccountNotFound` for an unknown account, before the closed-position check (SPL-062); `cancel_transaction` and `correct_transaction` say a starved management fee is `CascadingOversell` (FEE-027); `apply_due_fee_deductions` says what it skips and what it leaves for the next run (FEE-047, FEE-049). The "Known gaps" paragraph is removed.
- 2026-10-10 — DEBT-088: the contract brought to the code. Rows added: `upsert_holding_note`, `delete_holding_note` (HNO-020/021), `get_global_performance` (GPF-010). Codes added where the code returns them: `TotalAmountBelowFees`, `UnitPriceOutOfRange` (`buy_holding`, `sell_holding`, `correct_transaction`), `CascadingOversell`, `ArchivedAssetSell` (`sell_holding`), `SplitFactorNotPositive`, `SplitFactorIsOne` (`correct_transaction`), `InterestNotEligible` (`record_interest`), `InvalidDate`, `DateInFuture` (`get_account_details`). Codes struck, never returned: `AssetNotFound`, `AssetNotHeld`, `ManagementFeeOnCashAsset`, `InvalidDate` on `create_fee_schedule`, `InvalidDate` on `update_fee_schedule` (FEE-032 amended). Types completed from the bindings: `Account` and its two inputs, the buy, sell and correct inputs, `TransactionType`, `HoldingDetail`, `ClosedHoldingDetail`, `AccountDetailsResponse`, `PerformancePeriod`; types defined: `CancelTransactionDTO`, `RecordInterestDTO`, `HoldingNote` and its inputs, `HoldingPeriodPerformance`.
- 2026-10-04 — DEBT-067 (TRX-066): `validate_opening_balance_draft` is also called for a corrected opening balance; its shape is unchanged.
- 2026-10-04 — names: `SplitDraft` → `StockSplitDraft`, `SplitDraftPreview` → `StockSplitPreview`, `SplitPositionPreview` → `StockSplitPosition`, `validate_split_draft` → `validate_stock_split_draft`, `TransactionDraftPreview` → `TransactionPreview`, `OpeningBalanceDraftPreview` → `OpeningBalancePreview`. Shapes unchanged.
- 2026-10-04 — DEBT-071 (SPL-062/063): `validate_split_draft(SplitDraft) -> SplitDraftPreview { factor, position, price_after_split }` checks a split being entered without writing; `record_split` (SPL-010) and `TransactionType::Split` documented.
- 2026-10-04 — DEBT-070 (TDI-030/031): `TransactionDraftPreview.realized_pnl` added — the draft check of a new sale returns the gain it would realize.
- 2026-10-03 — DIV-040: `DraftKind` gains `Dividend`; `validate_transaction_draft` returns a corrected dividend's total (amount × exchange rate, rounded down).
- 2026-10-03 — TRX-066: `validate_opening_balance_draft(OpeningBalanceDraft) -> OpeningBalanceDraftPreview { zero_cost }` checks an opening balance draft without writing; `TransactionDraftTask` gains `TotalCostMissing`.
- 2026-10-03 — CSH-062: `buy_holding`, `sell_holding` and `validate_transaction_draft` return `TradeOnCashAsset` for a Cash Asset.
- 2026-09-28 — TRX-062: `validate_transaction_draft(TransactionDraft) -> TransactionDraftPreview { unit_price, total_amount }` checks a transaction draft without writing. `TransactionDraft { kind: Purchase | Sell, account_id, asset_id, date, quantity, entered: EnteredAmount, correcting: Option<transaction_id> }`; `EnteredAmount = UnitPrice { unit_price, exchange_rate, fees } | Total { total, exchange_rate, fees }` (tag `mode`). Only three new codes (`TransactionDraftTask`); every figure rejection (from `InvalidDate` on) reuses the recording command's `AccountError` code.
- 2026-09-27 — DEBT-033: `HoldingDetail.current_value` (MKT-143) and `.weight_pct` (ACD-052) computed by the backend; `market_value` listed. `correct_transaction` on an `OpeningBalance` takes the total cost as `total_amount` and derives the unit price (TRX-051); the caller's `unit_price` is ignored.
- 2026-09-19 — FEE-028/029: `ManagementFeeDTO.percent_micros` becomes optional beside the new `resulting_quantity_micros` (exactly one); `preview_management_fee` + `ManagementFeeRemoval { held_quantity, removed_quantity, percent_micros }` added; errors `ManagementFeeAmountInvalid`, `ResultingQuantityNegative`, `ResultingQuantityNotBelowHeld { held_quantity }`; `ManagementFeesDisabled` (FEE-077) and `QuantityNotPositive` now listed where the code already raised them
- 2026-09-19 — SYN-064 amended: applied changes raise no event of their own (`HoldingNoteUpdated` is published by local note writes only); every account view subscribes to `SyncCompleted` and re-fetches once per sync
- 2026-09-12 — `HoldingNoteUpdated` event (HNO-043): published by note upsert / delete and by `apply_holding_note` (SYN-064); Account Details subscribes to it instead of the bare `SyncCompleted` marker
- 2026-08-22 — Amended by `multi-device-sync` + `sync-conflict-resolution` specs: `HoldingDetail.inconsistency` and `AccountSummary.has_inconsistent_holding` (derived, SYN-040 / CFR-042); `FeeSchedule.last_applied_period` documented as the derived read of the synced catch-up record (CFR-044); `apply_due_fee_deductions` runs the launch sync first (SYN-060); `Account.name` / `update_account.NameAlreadyExists` bind the name being set (CFR-035).
- 2026-05-29 — Added by `account-performance` spec: `get_account_performance` (+ `AccountPerformanceResponse`, `PerformancePeriod`, `PerformanceMetric` types; PRF-060 re-uses existing subscribed events)
- 2026-05-31 — Added by `cash-dividend` spec: `record_dividend` (+ `DividendDTO`); `TransactionType::Dividend` variant; `HoldingDetail.dividends_received` + `.total_return_pct`; `AccountDetailsResponse.total_dividends_received`; edit/delete reuse `correct_transaction`/`cancel_transaction` (DIV-040/041)
- 2026-05-31 — `cash-transaction-history` (CSH-110/111): no command change — cash Deposit/Withdrawal edit reuses `correct_transaction` and delete reuses `cancel_transaction` (both already accept the cash `TransactionType`s); the feature is a frontend entry point (cash-row inspect action + dedicated cash modals in edit mode). Contract surface unchanged.
- 2026-06-02 — Added by `fx-rate` spec: `CurrencyRateUpdated` subscribed event (FXR-037) — the `account_details` and `account_performance` views re-fetch when an FX rate changes so foreign-currency holdings revalue. No command change.
- 2026-06-16 — Amended by `account` spec (ACC-023/024, accounts-overview metrics): `AccountSummary` gains `total_unrealized_pnl: Option<i64>` (account-wide unrealized P&L, MKT-040 algorithm) and `ytd_performance_pct: Option<i64>` (year-to-date performance reusing PRF-034). No new command — `get_account_summaries` returns the enriched rows.
- 2026-06-11 — Added by `free-share-distribution` spec: `record_free_shares` (+ `FreeSharesDTO`); `TransactionType::FreeShares` variant + its `Transaction` packing convention; FSD-040/041 cross-refs on `correct_transaction`/`cancel_transaction`'s `CascadingOversell`; edit/delete reuse those commands.
- 2026-06-30 — Added by `management-fee-deduction` spec: `record_management_fee`, `create_fee_schedule`, `update_fee_schedule`, `delete_fee_schedule`, `get_fee_schedule`, `apply_due_fee_deductions` (+ `ManagementFeeDTO`, `FeeFrequency`, `FeeSchedule`, `CreateFeeScheduleDTO`, `UpdateFeeScheduleDTO`); `TransactionType::ManagementFee` variant; `HoldingDetail.management_fees` + `AccountDetailsResponse.total_management_fees`; `FeeScheduleUpdated` event (published + Account Details subscribes); FEE-063 cross-ref on `correct_transaction`'s `CascadingOversell`; edit/delete of a deduction reuse `correct_transaction`/`cancel_transaction`.
- 2026-07-04 — Added by `interest-credit` spec: `record_interest` (+ `RecordInterestDTO`, `InterestError`); `TransactionType::Interest` variant + its zero-cost `Transaction` packing (INT-024); the Cash Asset as a valid target (INT-023); `AccountError::InterestAmountInvalid`; INT-040/041 cross-refs — edit/delete reuse `correct_transaction`/`cancel_transaction`. Same session: `add_account`/`update_account` DTOs gain `management_fees_enabled` (FEE-075) and `get_account_details` gains `HoldingDetail.market_value` + `fee_rate_percent_micros` and `AccountDetailsResponse.total_net_cash_input` (ACD-052/053, FEE-074).
- 2026-07-05 — Input-column refresh: `get_account_details` gains `as_of_date: Option<String>` (as-of read-only view) and `get_account_performance` gains `asset_id: Option<String>` (position-scoped series, PRF-080) — both shipped earlier, now reflected in the tables above. No new command.
- 2026-09-14 — Amended by `account` spec (ACC-027/028): `get_account_summaries` returns `AccountSummaries` — the rows plus a `PortfolioTotal` in the reference currency, flagged incomplete when an account with no usable rate held a non-zero figure; the accounts list re-fetches on `CurrencyRateUpdated` and `CurrencyPairUpdated` (ACC-033). No new command or error.
- 2026-09-28 — TXL-060: `get_account_journal(account_id, JournalFilter) -> AccountJournal` — the account's transactions oldest first with `cash_out` / `cash_in` / `cash_balance` from the cash balance rules (interest on the cash line included, INT-023); the filter picks rows (and `newest_first` their order), the balance runs over all.
- 2026-09-28 — PRF-087: `AccountPerformanceResponse` (returned by `get_account_performance` and `get_global_performance`) gains `lifetime_unavailable: Option<LifetimeUnavailable>` — the earliest zero-cost opening balance in scope, or no invested capital.
- 2026-10-09 — AGT-045: `JournalRow` gains `recorded_by: Option<AgentRecording>`, the AI agent session that recorded the transaction.
- 2026-10-24 — #511 (TRF-060 to TRF-062): `get_transfer -> TransferView` and `get_transfer_rate -> Option<i64>`, both `TransferError`; `JournalRow` gains `transfer_account_id: Option<String>`.
