# Business Rules — Financial Asset Transaction (TRX)

## Context

A `Transaction` represents a financial event affecting an asset's quantity and cost basis within a specific account. This feature allows users to record purchases (and later sales) of financial assets (Stocks, ETF, Digital Assets, etc.). These transactions are the source of truth for calculating current holdings (quantity and average purchase price) and historical performance.

The `Transaction` entity owns its own bounded context (`context/transaction/`). As this feature spans multiple bounded contexts (`transaction/`, `account/`, and `asset/`), the orchestration logic resides in a dedicated Use Case within `src-tauri/src/use_cases/`, ensuring atomic updates across entities. The use case calls `TransactionService` (persists the transaction, publishes `TransactionUpdated`), then calls `AccountService` (updates the Holding); it queries `asset/` only for existence and archive-status checks.

### Holding entity

The `Holding` entity represents the current state of a financial position: an asset held within an account. It is owned by the `account/` bounded context and replaces the former `AssetAccount` entity (see [ADR-002](../adr/002-replace-asset-account-with-holding.md)). All financial fields are stored as `i64` fixed-point per [ADR-001](../adr/001-use-i64-for-monetary-amounts.md), on the scales of TRX-024.

---

## Entity Definition

### Transaction

Represents a single purchase (or sale) event for an asset in an account.

| Field              | Business meaning                                                                                                                                                                                                                                             |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `id`               | Unique identifier of the transaction.                                                                                                                                                                                                                        |
| `account_id`       | The account where the transaction occurred.                                                                                                                                                                                                                  |
| `asset_id`         | The financial asset involved in the transaction.                                                                                                                                                                                                             |
| `transaction_type` | Type of transaction: `Purchase`, `Sell`, `OpeningBalance`, and the kinds other specs add (`Deposit`, `Withdrawal`, `Dividend`, `FreeShares`, `ManagementFee`, `Split`, `Interest`, `WriteOff`, `TransferOut`, `TransferIn`). Immutable once saved (SEL-035). |
| `date`             | Date when the transaction was executed.                                                                                                                                                                                                                      |
| `quantity`         | Number of units acquired (positive, on the scale of TRX-024); 0 on a split (SPL-010) and a dividend (DIV-023).                                                                                                                                               |
| `split_factor`     | A split's factor (stored in micros); absent on every other type (SPL-010).                                                                                                                                                                                   |
| `dividend_amount`  | A dividend's net amount (stored in micros); absent on every other type (DIV-023).                                                                                                                                                                            |
| `unit_price`       | Price per unit in asset's currency (stored in micros: value \* 10^6).                                                                                                                                                                                        |
| `exchange_rate`    | Exchange rate between asset currency and account currency (micros).                                                                                                                                                                                          |
| `fees`             | Transaction fees in the account's currency (stored in micros).                                                                                                                                                                                               |
| `total_amount`     | Total cost in account's currency (incl. fees, stored in micros).                                                                                                                                                                                             |
| `note`             | Optional user comment.                                                                                                                                                                                                                                       |
| `created_at`       | The moment the transaction was entered (ISO 8601, UTC): the order of transactions sharing a date, unknown for one entered before it was kept (TRX-036).                                                                                                      |

### Holding

Represents the current state of a position (asset held within an account). Computed from transactions.

| Field           | Business meaning                                                                                                             |
| --------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `id`            | Unique identifier of the holding.                                                                                            |
| `account_id`    | The account holding the asset.                                                                                               |
| `asset_id`      | The financial asset held.                                                                                                    |
| `quantity`      | Current number of units held (i64, on the scale of TRX-024).                                                                 |
| `average_price` | Volume-weighted average purchase price in account currency (i64 micros); under FIFO the cost of its lots per unit (CBM-027). |

---

## Business Rules

### Eligibility and Initiation

**TRX-010 — Purchase entry point (frontend)**: A purchase can be initiated from three entry points: (1) the "Assets" table (contextual action on an asset) — navigates to the full transaction form page; (2) the "Account Details" view standalone button — navigates to the full transaction form page; (3) a holding row in "Account Details" — opens a `BuyTransactionModal` (inline modal, both account and asset pre-determined). Entry points (1) and (2) use page navigation because account or asset selection is still needed. Entry point (3) uses a modal because both contexts are already fixed, consistent with the sell flow (SEL-010).

**TRX-011 — Contextual pre-filling (frontend)**: When initiated from a specific asset (entry point 1), the asset is pre-selected and the user selects the account. When initiated from the account standalone button (entry point 2), the account is pre-selected and the user selects the asset. When initiated from a holding row (entry point 3), both account and asset are pre-filled and read-only — no selection needed.

**TRX-012 — One set of rules whatever records it (backend)**: A transaction follows the same rules whatever records it — the window, the command line, an AI agent or an import: the same entry, judged after the same transactions, is taken or refused alike, with the same reason (owner, 2026-10-25). An import judges its rows in the order IMP-035A gives them, and adds the deposit a purchase the cash cannot fund needs instead of refusing it (IMP-038).

### Creation

**TRX-020 — Field validation (backend)**: A transaction is valid if: `account_id` and `asset_id` exist, `date` is not in the future and not before `1900-01-01`, `quantity` is strictly positive, `unit_price` is positive or zero, `exchange_rate` is strictly positive, and the backend-computed `total_amount` is positive. No price, rate, fee or total passes a trillion units of money (10¹⁸ micro-units), what every device reads (SYN-034; owner, 2026-11-07): one that does is refused with a specific error, as is a dividend's amount past it (DIV-021) and a transfer's cost or its unit price (TRF-011); a unit price a typed total gives past it is refused as that price (TRX-060). A figure computed past the integer range is held at its end, never wrapped, and so refused. A write whose replay would compute a figure past a trillion — a realized P&L, a cost moved, a unit cost, an average price — is refused with the specific error of that figure, nothing written (SYN-034). A transfer's figures are checked by TRF-011 instead. A split's factor (SPL-011) and a dividend's net amount (DIV-021) are checked in `quantity`'s place, `quantity` being 0 on both. A share exchange's parts are checked as SHX-010 and SHX-011 say: its cash part has no quantity, and a side's cost can be 0 (SHX-020, SHX-022). A Fraction's unit price is in the account's currency, at a rate of one (FRA entity).

**TRX-021 — Multi-currency semantics (backend)**: The `unit_price` is stored in the asset's native currency. The `exchange_rate` is the conversion rate from the asset's currency to the account's currency, and is stored explicitly with the transaction. An opening balance (TRX-047), a transfer's sides (TRF-022) and a share exchange's two sides (SHX-020, SHX-022) are the exceptions: their unit price is a cost per unit in the account's currency, a transfer in's rate converts the sending account's currency to its own, a share exchange's given side carries a rate of one and its received side the rate of the value of the shares received; a share exchange's cash part has no quantity, and its unit price is the cash paid in the given asset's currency (SHX-021); a Fraction's unit price is in the account's currency, at a rate of one (FRA entity).

**TRX-022 — Holding quantity update (backend)**: Creating a purchase transaction increases the `Holding.quantity` for the specified asset and account.

**TRX-023 — Form default values (frontend)**: The transaction date defaults to the current day. The `transaction_type` defaults to `Purchase` and is not displayed in the form while only `Purchase` is supported. `exchange_rate` defaults to 1.0.

**TRX-024 — Fixed-point representation (frontend + backend)**: Every figure is stored as a 64-bit integer (`i64`), as per [ADR-001](../adr/001-use-i64-for-monetary-amounts.md). A quantity of a non-cash asset is stored in hundred-millionths (×100,000,000, `QUANTITY_UNIT`), so it carries eight decimals; a quantity of a Cash Asset, a price, a rate, fees, a total, a split's factor and a dividend's amount are in micro-units (×1,000,000, `MICRO`), so they carry six. Scales stay inside the core for a quantity, on every surface but a CSV import's preview (TRX-024B, IMP-066); the window exchanges the other figures in micro-units, converted at the UI boundary, the AI agent connection and the command line as decimal text (AGT-014, CLI-015, CLI-021). A figure shown has three decimal places, unless its own rule says otherwise (TRX-024I, SPL-060). A form field filled from a recorded or computed figure shows every decimal the figure carries, and at least three, so that a form saved without typing sends back the figures it was filled with; a price recorded with a trade carries the trade's unit price to its last decimal.

**TRX-024A — What is given as a quantity (frontend + backend)**: The tools of the AI agent connection (AGT-070, AGT-072, AGT-081, AGT-083, AGT-087, AGT-088) and the window's journal (SPL-060, DIV-050) give a split's factor (SPL-010) and a dividend's net amount (DIV-023) as the transaction's quantity; the command line, which records no split, does so for a dividend (CLI-021). An answer that returns a whole transaction, a recording's or a correction's, also carries `split_factor` and `dividend_amount` as such.

**TRX-024B — A quantity crosses as decimal text (frontend + backend)**: The window, the AI agent connection (AGT-014) and the command line (CLI-021) read a quantity as decimal text, with a dot and without trailing zeros: up to eight decimals for a non-cash asset, up to six for a Cash Asset, a split's factor and a dividend's amount (TRX-024A). The window sends a quantity as decimal text, and a split's factor or a dividend's amount in micro-units when recording it, as decimal text when correcting it; an AI agent sends a figure as AGT-048 says, the command line as CLI-015 says. A satoshi typed as `0.00000001` reads back as `0.00000001` through all three.

**TRX-024G — A text the core does not read as a quantity (backend)**: The core reads digits with at most one dot, an optional minus before them, and spaces around them. Any other text, or one with more decimals than its figure carries, even zeros, is refused: in the window with a specific error, to an AI agent as an invalid figure (AGT-048), on the command line as a usage error (CLI-015, CLI-022).

**TRX-024H — What a form keeps of a quantity (frontend)**: A form keeps the first eight decimals of a typed quantity of a non-cash asset, the first six of a Cash Asset's, a split's factor and a dividend's amount. A calculation's result (NUM-012) is rounded at the eighth decimal, never written with an exponent, then kept the same way.

**TRX-024I — How a quantity shows (frontend)**: A journal row shows a quantity of a non-cash asset with at least three decimals and up to eight, and a Cash Asset's or a dividend's with three (TXL-025). A holding of a non-cash asset, a form's read-only line, a message and an AI agent's request dialog show it trimmed, up to eight; a sale's maximum and its oversell message show at least six and up to eight; the Cash Holding shows two.

**TRX-024J — A quantity left at zero (frontend)**: A typed quantity that what the form keeps (TRX-024H) leaves at zero reads as zero, so the form's record action stays inactive; an interest credit keeps it active and refuses the zero on submit (INT-021).

**TRX-024C — The largest quantity (backend)**: A transaction's quantity cannot pass 1,000,000,000 units of a non-cash asset, or 100,000,000,000 units of a Cash Asset, the same limits every device reads (SYN-034); a dividend's amount, money, meets TRX-020's limit on money instead; a deposit's or a withdrawal's amount is the cash line's quantity and so meets the Cash Asset's limit, below TRX-020's, the bound sync reads a quantity to (SYN-034); a holding of a non-cash asset cannot pass 92,233,720,368.54775807 units, what storage holds. A recording or a correction past either, its replay included, is refused with a specific error; a merged ledger past what storage holds stands at it (CFR-042).

**TRX-024D — A correction sent back unchanged (backend)**: A correction whose quantity is the one its surface read leaves the stored quantity as it is, every decimal included.

**TRX-024E — A portfolio already past the largest quantity (backend)**: A portfolio that holds a quantity past what storage holds (TRX-024C) when this representation arrives is left as it was: the migration fails, and UPD-034 and UPD-035 apply.

**TRX-024F — A computed quantity (backend)**: A quantity computed by FEE-022, FEE-041, INT-022 or SPL-020 is floored at the scale of TRX-024.

**TRX-025 — Holding cost basis update (backend)**: Creating a purchase transaction updates the `Holding.average_price` using the VWAP method (TRX-030).

**TRX-026 — Total amount computation for purchases (backend)**: For `Purchase` transactions, `total_amount` is computed by the backend as `floor(floor(quantity × unit_price / QUANTITY_UNIT) × exchange_rate / MICRO) + fees` (fees increase cost). All values are `i64` (TRX-024): the quantity in hundred-millionths, the other figures in micro-units; arithmetic uses `i128` intermediates to prevent overflow. `total_amount` is never received from the frontend — the DTO (`CreateTransactionDTO`) intentionally omits it. The form displays the total returned by the transaction draft check (TRX-062), which applies this formula; it does not compute it. For `Sell` transactions, the formula differs in fee sign — see SEL-023. In total-entry mode the user-typed total is stored instead and this formula does not apply — see TRX-060.

**TRX-027 — Atomicity of transaction and holding updates (backend)**: The transaction record insert and all associated `Holding` mutations (quantity and average_price) must be performed within a single database transaction. A failure in any step rolls back the entire operation.

**TRX-028 — A purchase on an archived asset leaves it archived (backend)**: A `Purchase` recorded or corrected on an archived asset is saved like any other, and the asset stays archived: recording a transaction never changes an asset. The user brings an asset back by unarchiving it (AST-018). `Sell` transactions on an archived asset are rejected (see SEL-037).

**TRX-029 — Archived asset confirmation (frontend)**: _Retired._ No form asks for a confirmation before saving a purchase on an archived asset: nothing happens to the asset (TRX-028), so there is nothing to confirm.

### Update and Deletion

**TRX-030 — VWAP Calculation (backend)**: Average purchase price for a `Holding` is calculated using the Volume Weighted Average Price (VWAP) method: `average_price = Sum(total_amount_i) / Total Quantity`, where `total_amount_i` is computed per TRX-026 (fees included). This ensures the displayed transaction cost and the cost basis use the same value. Only `Purchase` transactions are included. An account on FIFO sets its average price from its lots instead (CBM-027). _(Extended by TRX-048 to include `OpeningBalance` transactions.)_ This rule applies on creation (TRX-025) and on recalculation triggered by modification or deletion. A Fraction takes units as a sale does (FRA-020).

**TRX-031 — Transaction modification (backend)**: Modifying a transaction triggers a full recalculation of the `Holding` cost basis and quantity for the `(account_id, asset_id)` pair, processing all associated transactions in chronological order (TRX-036). A part of a transfer is corrected as its transfer, never alone (TRF-030, TRF-031), and a part of a share exchange as its share exchange (SHX-031). A Fraction is corrected so, as FRA-030 says.

**TRX-032 — Modifiable fields (backend)**: A correction changes a transaction's date, quantity, unit price, exchange rate, fees, total amount and note. It changes neither its type (SEL-035), nor its account, nor its asset: a transaction entered on the wrong asset or account is deleted (TRX-034) and entered again.

**TRX-033 — Update field validation (backend)**: When modifying a transaction, the same field constraints as TRX-020 apply. When the `Sell` transaction type is active, editing a purchase transaction must also verify that no subsequent sell in the chronological sequence for the `(account_id, asset_id)` pair would become invalid (oversell) as a result — see SEL-032.

**TRX-034 — Transaction deletion (backend)**: Deleting a transaction triggers a recalculation of the `Holding` for the `(account_id, asset_id)` pair. If no transactions remain for that asset in the account, the `Holding` record is removed. Deleting a part of a transfer removes the whole transfer (TRF-040). Deleting a part of a share exchange removes the whole share exchange (SHX-040). A Fraction is removed so, alone (FRA-040).

**TRX-035 — Deletion confirmation (frontend)**: Deleting a transaction requires a user confirmation dialog to prevent accidental data loss.

**TRX-036 — Chronological integrity (backend)**: Recalculations of `Holding` state following a transaction mutation must process all associated transactions for the specific `(account_id, asset_id)` pair in chronological order (`date ASC, created_at ASC`) to ensure the cost basis and quantity remain accurate. When two transactions share the same date, the one with the earlier `created_at` timestamp is processed first. Every transaction carries the moment it was entered (`created_at`, ISO 8601 in UTC), set when it is recorded, to guarantee this ordering. A transaction recorded before that moment was kept holds `1970-01-01T00:00:00Z`, the moment it was entered being unknown, so it is processed first on its date.

**TRX-037 — TransactionUpdated event (backend)**: After any successful transaction mutation (create, update, or delete), the `TransactionService` (owned by the `transaction/` bounded context) publishes a `TransactionUpdated` event on the event bus. The use case delegates to the service; the service owns the event publication (B8 compliance). This event is distinct from `AccountUpdated`: `AccountUpdated` signals structural account changes; `TransactionUpdated` signals position-data changes.

**TRX-038 — Holdings refresh on event (frontend)**: Upon receiving a `TransactionUpdated` event, the frontend refreshes the holdings data for the affected account so that the displayed portfolio state reflects the mutation. The implementation mechanism (store slice, local re-fetch, etc.) is left to the feature-planner. _(Resolved by ACD-039/040: `useAccountDetails` re-fetches on `TransactionUpdated` directly; no separate store layer needed.)_

### Lifecycle Management

**TRX-040 — Zero quantity handling (backend)**: If a `Holding.quantity` reaches zero due to `Sell` or write-off (WOF-020) transactions, the `Holding` entity remains in the database to accommodate potential future purchase transactions. The `average_price` is maintained at its last known value until the next purchase transaction initiates a new VWAP calculation. _(Activated by the SEL spec.)_

**TRX-041 — Buy-from-holding-row modal (frontend)**: When a purchase is initiated from a holding row (TRX-010 entry point 3), the form opens as a `BuyTransactionModal`. Account and asset are pre-filled from the holding row context and are read-only (TRX-011). Default values follow TRX-023 (date=today, exchange_rate=1.0, fees=0). The exchange rate field is visible only when the asset currency differs from the account currency (consistent with SEL-036). On success the modal closes and a success snackbar is shown; the holdings view refreshes via the existing `TransactionUpdated` event (TRX-038).

### Opening Balance (042–059, 065–066)

**TRX-042 — Opening balance transaction type (backend)**: A `TransactionType::OpeningBalance` variant allows users to seed an existing position — recording the quantity held and total cost paid before they began tracking in Folioneer — without re-entering the full purchase history. An `OpeningBalance` transaction is stored and processed alongside regular `Purchase` and `Sell` transactions in chronological recalculation.

**TRX-043 — Opening balance form fields (frontend)**: The opening balance form collects four fields: the target asset (selectable from all active assets), a date, a quantity (units held), and a total cost (total amount paid, in the account's currency). No fees field and no exchange rate field are shown.

**TRX-044 — Opening balance quantity validation (frontend + backend)**: Quantity must be greater than zero. The submit action is disabled while quantity is zero or empty.

**TRX-045 — Opening balance total cost validation (frontend + backend)**: Total cost must not be negative; a total cost of **zero is valid** — a zero-cost position (e.g. a mined, gifted, or airdropped asset seeded as a starting position) is the distinguishing case for the open-balance / "New position" flow versus a buy/sell transaction. Quantity must still be strictly positive (TRX-044). The submit action is disabled while total cost is empty or negative, and enabled at zero. A zero-cost position has `unit_price` and cost basis `0`.

**TRX-046 — Opening balance date validation (frontend + backend)**: Date is required and must not be in the future, consistent with TRX-020. The submit action is disabled while the date is empty, invalid, or in the future.

**TRX-047 — Opening balance stored fields (backend)**: An `OpeningBalance` transaction is persisted with `total_amount` = user-entered total cost (micro-units), `unit_price` = `floor(total_cost × QUANTITY_UNIT / quantity)` (micro-units, consistent with TRX-026 floor notation), `fees = 0`, `exchange_rate = 1_000_000`. The total amount formula defined in TRX-026 does not apply — `total_amount` is set directly from user input, both on creation and on edit.

**TRX-048 — Opening balance VWAP participation (backend)**: `OpeningBalance` transactions participate in VWAP recalculation identically to `Purchase` transactions: their `total_amount` and `quantity` are included in the Σ of TRX-030. This extends TRX-030 to cover both `Purchase` and `OpeningBalance` types.

**TRX-049 — Multiple opening balances allowed (backend)**: Multiple `OpeningBalance` transactions may exist for the same (account, asset) pair, and may coexist with `Purchase` and `Sell` transactions for the same pair. Each participates in chronological recalculation (TRX-036) in date order alongside regular transactions.

**TRX-050 — Opening balance archived asset guard (backend)**: If the target asset is archived when an opening balance is submitted, the backend rejects with `ArchivedAsset`. The asset selector (TRX-043) lists only active assets, so this guard is reached only via a race condition (asset archived between form load and submission); the frontend displays the error inline.

**TRX-051 — Opening balance edit (frontend + backend)**: When editing an `OpeningBalance` transaction, the edit form shows date, quantity, and total cost — no fees field, no exchange rate field. The correction mechanism (TRX-031) is used. TRX-047 applies on edit: the entered total cost is stored as the transaction's total amount and the unit price is always derived from it as `floor(total_cost × QUANTITY_UNIT / quantity)` — any unit price sent is ignored; validation is that of TRX-044/TRX-045; TRX-026 does not apply.

**TRX-052 — Transaction list label (frontend)**: `OpeningBalance` entries are shown in the Transaction List with the label "Opening Balance", distinct from "Buy" and "Sell".

**TRX-053 — Opening balance amounts display (frontend)**: In the Transaction List, the unit price column for an `OpeningBalance` row displays the `unit_price` field stored by TRX-047. The total amount column shows the `total_amount` field (the entered total cost).

**TRX-054 — No realized P&L for opening balance (frontend)**: The realized P&L column is empty for `OpeningBalance` rows, as no gain or loss is crystallized at entry time.

**TRX-056 — Opening balance error variants (backend)**: The opening balance command exposes the following error variants: `QuantityNotPositive` (quantity ≤ 0), `InvalidTotalCost` (total cost < 0 — a zero total cost is valid per TRX-045), `DateInFuture` (date is in the future), `DateTooOld` (date before 1900-01-01, consistent with TRX-020/TRX-046), `AccountNotFound`, `AssetNotFound`, `ArchivedAsset` (asset archived — race condition per TRX-050; displayed as inline error), `OpeningBalanceOnCashAsset` (asset has `class = AssetClass::Cash` — see CSH-061; the user must use `record_deposit` instead). `DbError` covers unexpected persistence failures.

**TRX-057 — Opening balance loading state (frontend)**: While the submission is in progress, the submit button is disabled and shows a loading indicator.

**TRX-058 — Opening balance success feedback (frontend)**: On success, the modal closes and a success snackbar is shown. The Account Details holdings view refreshes via the existing `TransactionUpdated` event (TRX-038).

**TRX-065 — A zero-cost opening balance warns (frontend + backend)**: When the total cost of a new opening balance is 0, the user is warned: a total cost of 0 declares no net invested amount for the position, which may prevent the account's lifetime performance from being computed (PRF-087) or overstate it; the warning advises entering the position's value on that date instead. The core decides it (TRX-066), on a draft that can be recorded: the form shows it inline under the total cost, and the command line prints it after recording (CLI-020). It never blocks saving: a zero-cost position stays valid (TRX-045). It covers creating an opening balance, not editing one (TRX-051).

**TRX-066 — Opening balance draft check (frontend + backend)**: An opening balance as the user is still entering it, new or being corrected — account, asset, date, quantity and total cost — is checked without writing anything. The check reports the first problem, in this order: no account, no asset, no date, no total cost (one not typed yet is not a 0); then, among the rejections recording and correcting would make and in their order — a Cash Asset (CSH-061), a quantity not strictly positive (TRX-044), a negative total cost (TRX-045), a date they reject (unreadable, in the future, before 1900 — TRX-046, TRX-056). A draft without a problem answers whether its total cost is 0: the form of a new opening balance warns on it, the correction form does not (TRX-065). For a new opening balance, whether the account and the asset exist and whether the asset is archived is checked on saving (TRX-050, TRX-056); for a corrected one, what the recalculation of the holding still refuses — a later sale left without enough shares by the corrected quantity or date (SEL-032) — shows on saving. Both forms follow the check as TRX-063 says for a purchase or a sale: the draft is checked each time it changes, saving is enabled only once the latest draft checks without a problem, and stays disabled while a check runs or when the check itself fails. Recording and correcting run the same four checks, so the draft check cannot disagree with them.

### Total-Entry Mode (060–069)

**TRX-060 — Total-entry purchase (backend)**: `buy_holding` accepts an optional user-entered `total_amount` — the all-in amount debited by the broker, in account-currency micro-units, fees included. When provided, the typed total is ground truth: it is stored verbatim as `total_amount` (the TRX-026 formula does not apply) and the unit price is derived as `unit_price = round(((total_amount − fees) × MICRO × QUANTITY_UNIT) / (quantity × exchange_rate))`, rounding half away from zero, with `i128` intermediates. Validation: `total_amount` must be strictly positive (`TotalAmountNotPositive`) and at least `fees` (`TotalAmountBelowFees`) — the securities part `total_amount − fees` must not be negative. When absent, TRX-026 applies unchanged. Downstream consumers — VWAP (TRX-030) and realized P&L (SEL-024) — read the stored `total_amount` unchanged. The entry mode is not persisted: a correction (TRX-031) operates on the stored decomposition (`quantity`, `unit_price`, `exchange_rate`, `fees`) and recomputes `total_amount` per TRX-026, unless the correction itself supplies a typed total (TRX-061). For sells, see SEL-050.

**TRX-061 — Total-entry correction (backend)**: `correct_transaction` accepts an optional user-entered `total_amount` with the exact TRX-060 semantics. When provided on a `Purchase` correction, the typed total is ground truth: it is stored verbatim as `total_amount` and the unit price is derived per the TRX-060 formula, with the same validation (`TotalAmountNotPositive`, `TotalAmountBelowFees`, `UnitPriceOutOfRange`); the caller-supplied `unit_price` is ignored. When provided on a `Sell` correction, the SEL-051 semantics apply. On an `OpeningBalance` correction the typed total cost is used as sent (TRX-047/TRX-051). On every other transaction type the field is ignored — the type-specific recompute (TRX-026, CSH-022/032, DIV-040) applies as if it were absent. When absent, the existing recompute per TRX-026 applies unchanged.

**TRX-062 — Transaction draft check (backend)**: A transaction draft — a purchase or a sale as the user is still entering it: account, asset, date, quantity, and either a unit price with its exchange rate and fees or a typed total with its exchange rate and fees — is checked without writing anything. The check reports the first problem, in this order: no account, no asset, no date; a Cash Asset (CSH-062); a date recording rejects (unreadable, in the future, before 1900 — TRX-020); a quantity not strictly positive; negative fees (SEL-020); an exchange rate not strictly positive; for a typed total, a total not positive, a total below its fees for a purchase only (a sale has no fee floor — SEL-050), and a unit price derived from it that cannot be stored (TRX-061, SEL-051); a negative unit price; a total computed from the unit price that is not positive (TRX-020, SEL-020 — a sale whose fees reach its proceeds); then, for a new sale, what recording it would meet, the sale applied to the account in memory: nothing held on its date (SEL-012), a quantity above what was held then, reporting both quantities (SEL-021), a later sale, write-off or management fee left short (SEL-032), and a later reverse split left with nothing (SPL-021); an unknown account is refused there too (TRX-020). A corrected sale is not checked for lack of units here (SEL-012, SEL-021, SEL-032): recording the correction replays the ledger (SEL-030). Each is the same rejection recording would meet. The check does not cover what depends on more than the draft, which recording still rejects: an unknown asset; an unknown account, except for a new sale (TRX-020); cash short of a purchase (CSH-041), a sale of an archived asset (SEL-037), and a later sale left oversold by a corrected purchase (SEL-032). With no problem, the check returns the unit price and total recording would store (TRX-026, TRX-060, SEL-023, SEL-050). A recorded dividend being corrected is checked the same way (DIV-040): its quantity carries the dividend's amount, and the check returns the total recording would store — the amount at the exchange rate, rounded down — or the rejection recording would make (date, an amount or an exchange rate not strictly positive).

**TRX-063 — Transaction forms follow the draft check (frontend)**: The purchase and sale forms, and the correction form of a purchase, a sale or a dividend, send what the user entered to the draft check (TRX-062) as it changes, show the unit price or total it returns, and enable saving only once the latest draft has been checked without a problem; while a check is running, when it reports a problem, or when the check itself fails, saving stays disabled. The form shows the problem the check reports (TRX-067). A rejection that recording still makes (TRX-062) shows on save. The forms keep no copy of these rules (F32). The correction form of an opening balance keeps no copy either: it follows the opening balance draft check (TRX-066) in the same way.

**TRX-067 — A form says why it cannot be saved (frontend)**: A form that follows a draft check (TRX-063, TRX-066) never keeps saving disabled without a visible reason: it shows the first problem the check reports, in one of three places. On the field the problem concerns, as an error under it, once the user has typed in that field. As a plain hint beside the actions, saying what to enter (`Enter the quantity.`), while the user has not typed in that field yet — a field not filled is never shown as an error before it is touched. As an error beside the actions when the problem concerns no field (a check that could not run, a rejection on saving such as cash that is short). The error and the hint beside the actions are always in view, whatever the form's scroll position. A total that is not positive is shown on the unit price while the unit price is typed, on the total while the total is typed (TRX-060). The texts exist in both languages.

**TRX-064 — Assets a purchase or a sale is recorded on (frontend + backend)**: The backend lists the assets a purchase or a sale can be recorded on: every asset but the Cash Assets (CSH-018), archived ones included — a purchase on one is saved and leaves it archived (TRX-028), a sale of one is rejected on save (SEL-037). This rule sets no order. The add and edit transaction forms offer these assets. Recording a purchase or a sale on a Cash Asset is rejected whatever the interface (CSH-062).

---

## Workflow

```
[User initiates Purchase]
  → Modal: Add Purchase Transaction
          │
          ├─ [Select Account] (pre-filled if possible)
          ├─ [Select Asset] (pre-filled if possible)
          ├─ [Enter Date] (default: today)
          ├─ [Enter Quantity & Unit Price]
          ├─ [Enter Exchange Rate] (default: 1.0, hidden if same currency)
          ├─ [Enter Fees]
          ├─ [Enter Note] (optional)
          │
          └─ [Save] → Backend validates (TRX-020, TRX-033)
                     → Backend computes total_amount (TRX-026)
                     → Persists Transaction on the scales of TRX-024
                     → Updates Holding atomically (TRX-022, TRX-025, TRX-027)
                       using VWAP in chronological order (TRX-030, TRX-036)
                     → Publishes TransactionUpdated (TRX-037)
                     → Frontend refreshes holdings view (TRX-038)
```

---

## UX Draft

### Entry Point

- "Buy" action in the Assets table row.
- "Add Transaction" FAB in the Account Details view.

### Main Component

**FormModal** with the following fields:

- Account (Select)
- Asset (Combobox with fuzzy search)
- Date (Date picker)
- Quantity (Number field)
- Unit Price (Amount field with asset currency suffix)
- Exchange Rate (Number field, visible only if asset currency ≠ account currency)
- Fees (Amount field with account currency suffix)
- Total Amount (Amount field with account currency suffix; read-only in unit-price mode, filled by the draft check — TRX-063; typed in total mode, TRX-060)
- Note (Textarea, optional)

_`transaction_type` is not shown in the form. It is hardcoded to `Purchase` until the `Sell` type is introduced._

### States

- **Empty**: Form fields empty or defaulted.
- **Checking**: The draft check (TRX-062) is running; Save is disabled.
- **Loading**: Submitting the transaction.
- **Error**: A typed purchase total below its fees, on the Total field (TRX-060); a rejection on save.
- **Success**: Modal closes, success notification.

### User Flow

1. User clicks "Buy" on an asset.
2. Form opens with Asset pre-selected.
3. User selects the target Account.
4. User enters Quantity, Unit Price, and Fees.
5. As the fields change, the draft check runs (TRX-062): the form fills the read-only Total Amount and enables Save once it checks clean (TRX-063).
6. User clicks "Save".

## Cross-amendments

- **CFR-041** — when the portfolio is shared between devices, `created_at` is carried verbatim with the transaction and never re-derived, and the TRX-036 order gains a third key — transaction identity — for same-date, same-`created_at` entries from different devices (see `sync-conflict-resolution.md`).

---

## Open Questions

- [ ] TRX-024B: a CSV import still reads a quantity to the sixth decimal, its preview gives it in micro-units, and a row of `0.12345678` recorded by hand is no same quantity for IMP-036 (IMP-013A, #369).
