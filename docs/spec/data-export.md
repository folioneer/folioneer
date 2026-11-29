# Business Rules — Data export (EXP)

## Context

A user can always take their data elsewhere (#392, #509): every account, every asset, every transaction of every type and every recorded asset price leave Folioneer in a documented format, as CSV — a folder of files — or as JSON — one file. The format is written for someone reading it without Folioneer, and for the account import (IMP) to read back: an account's transactions of the five types the import reads come back to the same figures (EXP-050). Teaching the import the other types is its own issue.

The export is local: it writes where the owner chooses on this computer and sends nothing anywhere. It is where the backup of #508 will sit later.

With every transaction, the lots each sale, write-off, transfer out and share exchange's given side took under FIFO and every currency rate, the export lets the owner, or a tool of theirs, apply any tax model; nothing tax-specific is computed (owner, 2026-11-08, #517).

---

## Computed Concepts

The export persists nothing: what it writes is computed from the portfolio when asked.

### Export

| Concept      | Business meaning                                                                                           |
| ------------ | ---------------------------------------------------------------------------------------------------------- |
| `format`     | CSV — a folder of files (EXP-011) — or JSON — one file (EXP-012).                                          |
| `written_to` | The full path of the folder or the file written, in the folder the owner chose (EXP-016).                  |
| `counts`     | How many accounts, assets, transactions and prices it holds (EXP-016); its lots and rates are not counted. |

---

## Business Rules

### The action (010–019)

**EXP-010 — What an export is asked with (backend)**: An export is asked with its format, CSV or JSON, and a folder the owner chose on this computer; it writes there and nowhere else, and sends nothing anywhere.

**EXP-011 — The CSV folder (backend)**: An export in CSV writes a folder named `folioneer-export-{date}` holding the six tables as `accounts.csv`, `assets.csv`, `transactions.csv`, `prices.csv`, `lots.csv` and `rates.csv`.

**EXP-011A — Its format file (backend)**: The folder holds `format.json`, with `format`, `version` and `exported_at` as the JSON file has them (EXP-032), without the tables.

**EXP-011B — One file per account (backend)**: The folder holds one `transactions-{account}.csv` per account holding a transaction, with exactly that account's rows of `transactions.csv`, in their order (EXP-033) (owner, 2026-11-07).

**EXP-011C — An account's file name (backend)**: `{account}` is the account's name, its first 64 characters, with each of `< > : " / \ | ? *` and every control character replaced by `_`, so the folder stays valid on any system; when two names give one file name, case ignored, each of them becomes `transactions-{account}-{id}.csv`.

**EXP-011D — The import mapper (backend)**: The folder holds `import-mapper.json`, an import mapper that reads the per-account files (EXP-051) (owner, 2026-11-07).

**EXP-012 — The JSON file (backend)**: An export in JSON writes one file `folioneer-export-{date}.json` holding the six tables (EXP-032).

**EXP-013 — Its name (backend)**: `{date}` is today on this computer, `YYYY-MM-DD`.

**EXP-014 — Never over what is there (backend)**: When the name is taken in the chosen folder, ` (2)`, ` (3)`… is added before a file's extension or at the end of a folder's name, the first free one: an export never overwrites anything.

**EXP-015 — Complete or nothing (backend)**: What an export writes appears in the chosen folder complete or not at all. A folder that is not there or is not a folder is refused with a specific error; a write that fails — a folder that cannot be written, a full disk — leaves nothing of the export behind and is refused with another.

**EXP-016 — What an export reports (backend)**: An export that succeeds reports the full path of the folder or the file it wrote and how many accounts, assets, transactions and prices it holds, its lots and currency rates not counted; one that fails reports its reason, nothing having been written (EXP-015).

### What is exported (020–029)

**EXP-020 — What an export holds (backend)**: An export holds every account; every asset, the archived ones included — the Cash Assets excepted, each being the cash of its currency, not an asset the owner holds; every transaction of every account and every type; every recorded price of every asset; for every sale, Fraction (FRA-051), write-off, transfer out and share exchange's given side of an account under FIFO, the lots it took (EXP-026); and every recorded currency rate (EXP-027). Nothing is filtered by date, account or archive state.

**EXP-021 — What it leaves out (backend)**: An export holds no fee schedule (FEE), no holding note (HNO), no setting — the portfolio's country and reference currency among them —, no import mapper of the owner's, no AI agent's mark on a recording (AGT-045), no reason this computer's last fetch gave for an unpriced asset (MKT-220), no split a price provider reported (MKT-230) and nothing of sync. An asset's category is written by its name, not as a table.

**EXP-022 — Every link holds (backend)**: Every transaction an export holds names an account it holds and, but for the Cash Holding's, an asset it holds; a transfer's two sides and its fee in kind are in it together (TRF-020, TRF-029), but for the side a deleted account left, which is in it alone (TRF-041); a share exchange's parts are in it together (SHX-029); each per-account file holds exactly its account's rows of `transactions.csv`; and the counts told are those of what was written. A transaction recorded or removed while the export is written — by hand, by an AI agent, by an import or by sync — is in it whole or not at all. Each lot names a transaction the export holds (EXP-026), all read from the same history.

**EXP-023 — Figures as text (backend)**: Every figure is written as decimal text with a dot and no grouping mark, with every decimal it was recorded with and no trailing zero: a quantity of a non-cash asset to eight decimals at most (TRX-024), any other figure to six. A negative figure starts with `-`. A missing figure is an empty field in CSV, `null` in JSON. Dates are `YYYY-MM-DD`. The moment a transaction was entered is an ISO 8601 date and time in UTC, empty for one entered before that moment was kept (its unknown moment, TRX-036).

**EXP-024 — A transaction names what it touches (backend)**: Each transaction row carries its account's name and currency, and its asset's name, reference and ISIN beside the asset's identifier, so that a row reads on its own. The Cash Holding's transactions — a deposit, a withdrawal, interest on the cash — leave the asset's identifier, name, reference and ISIN empty.

**EXP-025 — Text as it is (backend)**: A text is written exactly as it was recorded, in CSV as in JSON: a line break stays, and a text starting with `=`, `+`, `-` or `@` is not guarded against a spreadsheet reading it as a formula (owner, 2026-11-07).

**EXP-026 — The lots a sale, Fraction, write-off, transfer out or share exchange's given side took (backend)**: For each sale, Fraction (FRA-051), write-off, transfer out and share exchange's given side of an account under FIFO, the export holds one row per lot it took (CBM-022): the transaction, its account and asset, the lot's acquisition date, the units taken from it and their cost, both as of that transaction, and whether the lot came from free shares or interest (CBM-020). A spin-off's given side writes one row for each lot of the original, with no units taken and the cost that lot gave (SHX-053).

**EXP-026A — A lot a transfer in brought (backend)**: A lot a transfer in brought keeps the date the sending account acquired it on; from an account under the weighted average, or carrying no lot, it is dated the transfer (CBM-024 (a), (c), (f)). A lot a share exchange's received side brought keeps the date the lot it came from was acquired on, and whether it came at no cost (SHX-023, SHX-023A).

**EXP-026B — A lot with no units (backend)**: A lot left with no units but a cost (CBM-028) gives a row of no units and that cost.

**EXP-026C — An inconsistent history (backend)**: In a history a merge left inconsistent (CFR-042), units no lot held give no row.

**EXP-026D — The weighted average (backend)**: An account under the weighted average takes no lot and has none.

**EXP-027 — The currency rates (backend)**: The export holds every recorded currency rate (FXR): its two currencies, its date, its rate and its source. A rate recorded, changed or removed while the export is read is in it as it was read or not at all; nothing else the export holds names a rate.

### The format (030–039)

**EXP-030 — CSV (backend)**: A CSV file follows the CSV standard (RFC 4180; owner, 2026-11-07): UTF-8 without a byte-order mark, fields separated by a comma, a field holding a comma, a quote or a line break quoted with `"` and its quotes doubled, every line — the last included — ended by CRLF, a header naming each column on the first line, in the order EXP-031 gives. A table with no row is its header alone.

**EXP-031 — The columns (backend)**: The tables, their columns in this order and what each holds:

| Table          | Columns                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `accounts`     | `id`, `name`, `bank`, `currency` (ISO 4217), `country` (ISO 3166-1 alpha-2, empty when none), `wrapper` (its identifier, ACC-040, empty when none), `holder` (as recorded, ACC-050, empty when none), `management_fees_enabled`, `cost_basis_method` (`WeightedAverage` or `Fifo`, CBM-010, the method its `realized_pnl` follows)                                                                                                                                                                   |
| `assets`       | `id`, `name`, `reference`, `isin` (empty when none), `kind` (`Listed`, `Crypto`, `Custom`), `class` (`Bonds`, `RealEstate`, `MutualFunds`, `ETF`, `ETP`, `Stocks`, `DigitalAsset`, `Derivatives`), `currency`, `category` (its name), `risk_level` (1 to 5), `exchange` (its ISO 10383 code, empty when none), `interest_bearing`, `price_typed_by_hand` (MKT-150), `archived`                                                                                                                       |
| `transactions` | `id`, `account_id`, `account_name`, `account_currency`, `date`, `type`, `asset_id`, `asset_name`, `asset_reference`, `asset_isin`, `quantity`, `unit_price`, `exchange_rate`, `fees`, `total_amount`, `realized_pnl`, `split_factor`, `dividend_amount`, `dividend_currency`, `write_off_reason`, `transfer_id`, `share_exchange_id`, `value_received`, `spin_off_percentage`, `operation_group_id` (the line's operation group, empty when in none, FRA-051), `added_deposit`, `note`, `entered_at` |
| `prices`       | `asset_id`, `asset_reference`, `date`, `price`, `currency` (the asset's), `source` (`Manual`, `YahooFinance`, `Agent`)                                                                                                                                                                                                                                                                                                                                                                               |
| `lots`         | `transaction_id`, `account_id`, `asset_id`, `acquired_on` (the lot's acquisition date), `quantity_taken` (the units taken from it), `cost_taken` (their cost, in the account's currency), `free` (from free shares or interest)                                                                                                                                                                                                                                                                      |
| `rates`        | `from_currency`, `to_currency` (ISO 4217), `date`, `rate` (units of `to_currency` per one `from_currency`), `source` (`Manual`, `Frankfurter`, `Ecb`, `Agent`)                                                                                                                                                                                                                                                                                                                                       |

A transaction's `type` is one of `Purchase`, `Sell`, `OpeningBalance`, `Deposit`, `Withdrawal`, `Dividend`, `FreeShares`, `ManagementFee`, `Split`, `Interest`, `WriteOff`, `TransferOut`, `TransferIn`, `ShareExchangeGiven`, `ShareExchangeReceived`, `ShareExchangeCash`, `Fraction`. `unit_price` is in the asset's currency and `exchange_rate` converts the asset's currency to the account's, but for an opening balance, a transfer's sides, a share exchange's two sides and a Fraction, whose unit price is in the account's currency (TRX-047, TRF-022, SHX-020, SHX-022, FRA entity), a share exchange's given side carrying a rate of one and its received side the rate that converts `value_received` to the account's currency, a transfer in's rate converting the sending account's currency to its own and a transfer out's rate of one, so a transfer's two sides read alike (TRF entity); `fees`, `total_amount` and `realized_pnl` are in the account's currency. On a split and on a dividend `quantity` is 0, their figures being `split_factor` — a split's new shares per old one (SPL-010) — and `dividend_amount` — a dividend's net amount (DIV-023) in `dividend_currency`, the currency it was entered in (DIV-029, DIV-043). `write_off_reason` is one of `NetworkFee`, `Dust`, `Lost`, `Other`. A flag — `management_fees_enabled`, `interest_bearing`, `price_typed_by_hand`, `archived`, `added_deposit`, `free` — is `true` or `false`. Each type fills its figures so: a purchase and a sale `quantity`, `unit_price`, `exchange_rate`, `fees` and `total_amount`, a sale `realized_pnl` too; a Fraction `quantity`, `unit_price`, `total_amount` (the cash credited) and `realized_pnl`, its fixed rate and fees left empty (FRA-051); an opening balance `quantity`, `unit_price` and `total_amount`, its cost; a deposit and a withdrawal `quantity` and `total_amount`, its amount; a dividend `quantity` (0), `dividend_amount`, `dividend_currency`, `exchange_rate` and `total_amount`, what the account was credited; free shares and interest on a holding `quantity`, at no cost; interest on the cash `quantity`, its amount; a management fee `quantity`, the units removed; a split `quantity` (0) and `split_factor`; a write-off `quantity`, `realized_pnl` — minus its cost, since it has no proceeds (WOF-021) — and `write_off_reason`, and `transfer_id` when it is a transfer's fee in kind (TRF-021); a transfer's sides `quantity`, `unit_price`, `exchange_rate`, `total_amount` and `transfer_id`; a share exchange's sides `quantity`, `unit_price` and `total_amount` in the account's currency, `exchange_rate` and `share_exchange_id`, its received side `value_received` too, and `value_received` being the value of one share received on the exchange's date, in the received asset's currency, or empty when there is none (SHX-011); its cash part `quantity` (0), `unit_price` (the cash paid, in the given asset's currency), `exchange_rate`, `total_amount` (the cash credited), `realized_pnl` and `share_exchange_id` (SHX-050). A figure a type does not fill is empty, even one stored at a fixed value — an opening balance's exchange rate of one (TRX-047) or a split's (SPL entity) — since nothing was typed for it.

**EXP-032 — JSON (backend)**: The JSON file is one object: `format` (`"folioneer-export"`), `version` (`6`; `1` held no `lots` or `rates`, `2` no account's `holder`, `3` no share exchange's `share_exchange_id` and `value_received`, `4` no spin-off's `spin_off_percentage`, `5` no `Fraction` type and no `operation_group_id`), `exported_at` (ISO 8601, UTC), then `accounts`, `assets`, `transactions`, `prices`, `lots` and `rates`, each an array of objects whose keys are EXP-031's columns, in the same order: a figure is a string (EXP-023), a flag a boolean, `risk_level` a number, an empty field `null`. A change to the format raises `version`.

**EXP-033 — The order of the rows (backend)**: Accounts and assets by name, then identifier; transactions by account name, then account identifier, then date, then the moment entered — an unknown moment first —, then identifier, the order the replay follows (TRX-036, CFR-041); prices by asset reference, then asset identifier, then date; lots in the order of their transactions, then oldest lot first (CBM-021); rates by `from_currency`, then `to_currency`, then date. Names and references compare by their characters, as written.

### Back in through the import (050–059)

**EXP-050 — The round trip (backend)**: An account's `transactions-{account}.csv`, read through `import-mapper.json` into a new account of the same currency and the same cost basis method (CBM-010), in a portfolio where the exported assets exist, gives that account the same holdings, the same cash and the same realized P&L as the original, when no holding of it is inconsistent (CFR-042), every one of its transactions is a purchase, a sale, a dividend, a deposit or a withdrawal; every asset it touches is in its currency (IMP-037), told apart by its ISIN or its reference (IMP-032) and, if it sells it, not archived (SEL-037); every quantity has six decimals at most (IMP-013A); every purchase's and sale's `total_amount` is what its quantity, unit price, a rate of 1 and its fees give (TRX-026, SEL-023, IMP-037); every purchase is funded by the cash the rows before it leave, in IMP-035A's order (IMP-038); and no dividend is dated on or before the day its asset was first held (DIV-011, IMP-035A). An account's file over 10 MB is beyond the import (IMP-010).

**EXP-051 — The mapper written beside it (backend)**: `import-mapper.json` is an import mapper (IMP-020) whose provider is "Folioneer export {date}": comma separator, dot decimal mark, year-month-day dates, UTF-8; its columns `date` for the date, `type` for the operation, `asset_isin`, `asset_reference` and `asset_name` for the asset, `quantity`, `unit_price`, `fees`, `total_amount` for the net amount and `account_currency` for the currency; and its operation types `Purchase` → purchase, `Sell` → sale, `Dividend` → dividend, `Deposit` → deposit, `Withdrawal` → withdrawal, every other type — a share exchange's three types among them — → not imported. It holds no asset match. The owner adds it to the import from its file (IMP-020B); a second export of the same day writes the same mapper, which the import then holds already — the round trip reads through that held mapper as written, not as the owner may have changed it since.

---

## Open Questions

None — the scope, the round trip, the per-account files and the CSV standard were settled on #509 (owner, 2026-11-07); the lots and the currency rates on #517 (owner, 2026-11-08).
