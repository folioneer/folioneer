# Business Rules — Account Performance (PRF)

## Context

The Account Performance feature presents how a single account's value has evolved over time, period by period, together with the performance earned in each period. A user opens an account and sees a table whose rows are calendar periods (months or years); each row shows the account's value at the end of that period and three performance figures — period-over-period, year-to-date, and since-inception — each expressed both as a currency gain and as a percentage.

Performance is measured **net of the user's own cash flows**: a deposit or withdrawal moves the account's value but is not itself performance. Period values are **reconstructed on demand** from the account's transaction history (which determines the units held and the cash balance at any past date) and the asset price history (which determines each asset's value at any past date) — no period value is persisted. This mirrors the project's existing model, where holdings are always rebuilt by chronological transaction replay rather than cached.

This is a **feature spec** spanning two bounded contexts: the `account` context owns transactions, holdings, and cash; the `asset` context owns recorded prices. Because the two contexts must not import each other (B2), the cross-context read is orchestrated by a dedicated use case in `use_cases/`, injecting `AccountService` and `AssetService` per B18 and B24. It builds on [`docs/spec/account-details.md`](account-details.md) (Global Value, holdings) and [`docs/spec/market-price.md`](market-price.md) (AssetPrice history).

All monetary values are `i64` micro-units per [ADR-001](../adr/001-use-i64-for-monetary-amounts.md).

---

## Computed Concepts

> This feature persists no new entity. The concepts below are computed read-only views, defined here in business terms; their wire shape is the contract's concern.

### Performance Period

A single calendar period (one month or one year) within the account's lifetime. Carries:

| Concept              | Business meaning                                                                                            |
| -------------------- | ----------------------------------------------------------------------------------------------------------- |
| `period`             | The calendar month or year the row represents.                                                              |
| `end_value`          | The account's Global Value at the last calendar day of the period, in the account's own currency (PRF-020). |
| `period_over_period` | Performance versus the immediately preceding period of the same granularity (PRF-033). Gain + percentage.   |
| `year_to_date`       | Performance from the start of the row's calendar year to the row's period end (PRF-034). Gain + percentage. |
| `since_inception`    | Performance from the account's inception to the row's period end (PRF-035). Gain + percentage.              |
| `annualized_yield`   | The since-inception performance as a yearly rate, year rows only (PRF-038). Gain + percentage.              |

### External Cash Flow

Money entering or leaving the account from outside the tracked world: a `Deposit` (inflow) or `Withdrawal` (outflow), plus an `OpeningBalance` seed (inflow — entry-date market value in windowed metrics, recorded cost in lifetime metrics, PRF-086). `Purchase` and `Sell` are internal conversions between cash and assets and are **not** external flows (PRF-030).

---

## Business Rules

### View Modes and Eligibility (010–019)

**PRF-010 — Entry point (frontend)**: The Account Details view exposes a "Performance" action in its header that navigates to the account performance page at route `/accounts/:id/performance`. The page is scoped to the single account identified by the route.

**PRF-011 — Two view modes (frontend)**: The page offers two mutually exclusive view modes: **month view** (one row per calendar month) and **year view** (one row per calendar year). A control lets the user switch between the available modes. "Month view" and "year view" are the canonical names used throughout this spec.

**PRF-012 — Year view always available (frontend + backend)**: The backend always computes the yearly series for any account, and the frontend offers the year view for every account.

**PRF-013 — Month view for every account (frontend + backend)**: The backend always computes the monthly series for any account, and the frontend offers the month view and the view-mode control for every account.

**PRF-014 — Default view mode (frontend)**: The page restores the account's last-used view mode (remembered per account in local storage). When the account has no remembered preference, the page opens in month view showing the current calendar year.

**PRF-015 — Year selector in month view (frontend)**: The month view displays the twelve months of a single calendar year and exposes a year selector to change which year is shown. The selector defaults to the current calendar year and offers every year from the account's first data year (PRF-040) through the current calendar year inclusive — the current year is always selectable even when the latest transaction falls in an earlier year. The year the user selects stays selected while the page is open: a refresh of its figures (a recorded transaction, a price update, a sync) or a change of asset scope (PRF-080) keeps it as long as the data still carries that year, and falls back to the default otherwise. Another account opens on its own default.

**PRF-016 — Invalid account guard (backend + frontend)**: If the `account_id` supplied to the backend does not correspond to an existing account, the read is rejected with a specific not-found error. The frontend transitions to the error state (PRF-052). This mirrors the Account Details guard (ACD-012).

### Period Value Computation (020–029)

**PRF-020 — Period value definition (backend)**: The value of a period is the account's Global Value (cash balance + Σ market value of non-cash active holdings, per CSH-094) evaluated as of the period's "period end", expressed in the account's own currency. The period end is the period's last calendar day for any completed period, and today's date for the in-progress current period (whose last calendar day is still in the future).

**PRF-021 — As-of-date holdings reconstruction (backend)**: The units held per asset and the cash balance at a period end are reconstructed by replaying all transactions dated on or before that period-end date, consistent with the chronological replay that derives current holdings (per the TRX/SEL/CSH replay model). Transactions dated after the period end do not contribute.

**PRF-022 — As-of-date price with carry-forward (backend)**: Each non-cash holding is valued using the most recent recorded `AssetPrice` whose `date` is on or before the period-end date. If the held asset has no recorded price on or before that date, the carry-forward finds none, and PRF-022A sets what the holding is worth.

**PRF-022A — With no recorded price, its cost basis (backend)**: Where an asset has no recorded price on or before a date, a holding of it is worth its cost basis on that date (ACD-023): its quantity times its average cost in the account, under the account's cost basis method (CBM-010) — what was paid for it, not zero (owner, 2026-11-14, #824). The rule holds wherever a holding is valued: a period's value (PRF-020, PRF-082), the account details (ACD-052B, MKT-143), the Global Value of an account (CSH-094, ACC-021) and the two readings of a price refresh (PMV-021, PMV-022). A valuation that names the carry-forward price alone keeps the recorded price and its own fallback: a fee's value (FEE-051), a transfer's and an opening balance's flow (TRF-026, PRF-086) and a window's start (ACD-056, ACD-057).

**PRF-022B — What that cost basis follows (backend)**: The average cost is the one the account's replay gives the holding on that date (TRX-030, CBM-027): a transfer carries it from one account to the other (TRF-020), so moving a holding with no recorded price between two accounts of one currency leaves the portfolio's value as it was, and between two currencies converts it at the transfer's rate (TRF-022); a split rescales it with the quantity (SPL-020); a sale realizes its gain and leaves the cost of what is left as it was; a management fee removes units and leaves the cost basis whole (FEE-022), so the holding's value does not move until a price is recorded. It is in the account's currency, whatever the asset's, and needs no exchange rate.

**PRF-022C — A holding that came in at no cost (backend)**: A holding whose cost basis is zero — free shares, or an opening balance at no cost — is worth `0` until a price is recorded; the whole of its value is then a gain.

**PRF-022D — It is no recorded price (backend)**: Valuing a holding at its cost basis records no price: the holding's price, its date, its source and its unrealized gain stay none (MKT-031).

**PRF-023 — Cash component (backend)**: The cash balance at period end (reconstructed per PRF-021 from the cash effects of `Deposit`, `Withdrawal`, `Purchase`, and `Sell` transactions per the CSH model) is included at face value in the account currency.

**PRF-024 — Single-currency scope (backend)**: A non-cash holding whose asset currency differs from the account currency contributes `0` to the period value; no exchange-rate conversion is performed in this version, consistent with CSH-094 and MKT-034. Multi-currency valuation is deferred until the FX-rate feature ships.

**PRF-025 — Calculation precision (backend)**: All value and performance computations use `i128` intermediates before scaling back to `i64` micro-units, per ADR-001 and ACD-024, except the annualized yield's power (PRF-038).

**PRF-026 — Recompute on read (backend)**: Period values and performance figures are computed on demand when the page is read; no period value is persisted to the database, per ADR-013. The single sources of truth remain the transaction history and the recorded price history.

**PRF-027 — Computation failure (backend)**: If the read fails while loading the account's transactions or any held asset's price history, the command is rejected with a generic database error and the frontend shows the error state (PRF-052). This is distinct from PRF-016 (a known account with no data succeeds with an empty result per PRF-043; only an unknown account yields not-found).

### Performance Metrics (030–039)

**PRF-030 — External cash flow definition (backend)**: Over any period, the net external cash flow is `Σ Deposit − Σ Withdrawal` for transactions dated within the period, plus any `OpeningBalance` seeded within the period (treated as an inflow). All three are taken in the account's own currency: `Deposit` and `Withdrawal` are already account-currency cash amounts. An `OpeningBalance` flow's value depends on the metric family (PRF-086): **windowed** metrics (period-over-period, year-to-date) take its entry-date market value (fallback: recorded cost), **lifetime** metrics (PRF-035) take its recorded total cost in account currency. `Purchase` and `Sell` are internal conversions and contribute nothing to net external flow. A transfer in counts as an inflow and a transfer out as an outflow, each valued as an opening balance is (TRF-026). A share exchange is no flow: value moves between two holdings of the account, and its cash part into its cash as a sale's proceeds do (SHX-026). A Fraction counts as a sale (FRA-022).

> Known limitation (FX): a non-cash `OpeningBalance` in a currency other than the account's contributes its cost as an inflow here but values to `0` in `end_value` (PRF-024, no FX yet), producing a since-inception discrepancy until the FX-rate feature ships. Consistent with the FX deferral in PRF-024 and MKT-034.

**PRF-031 — Net-of-flows gain (backend)**: A metric's performance gain = `end_value − start_value − net_external_flow_over_the_span`, where the start value, end value, and span are those defined by the specific metric — PRF-033 (period-over-period), PRF-034 (year-to-date), PRF-035 (since-inception). A `start_value` of `0` represents inception (no value was held before the span began).

**PRF-032 — Simple Dietz percentage (backend)**: A period's performance percentage is `gain × 100_000_000 / denominator`, expressed as `i64` micro-percent (e.g. 8.00 % = 8 000 000), where `denominator = period_start_value + Σ_f (flow_f × days_from_flow_to_period_end_f) / days_in_period`. Each external flow (PRF-030) is thus weighted by the fraction of the period remaining after its transaction date. All arithmetic uses `i128` intermediates with the `× 100_000_000` scale applied to the numerator **before** the division and truncation toward zero, consistent with the scaled-numerator integer form of MKT-035 (`gain` and all values in micro-units; the unit micros cancel, `× 100` yields percent, `× 1_000_000` yields micro-percent). When `denominator` is not positive (`≤ 0` — zero from a not-held/no-flow span, or negative when weighted outflows exceed the start value plus weighted inflows, e.g. an account drained early in the period after a profitable sale), the percentage is absent — a non-positive average capital base makes the ratio meaningless and would flip the sign of the reported percentage.

> Worked check: `gain` = €1 000 (1 000 000 000 micros), `denominator` = €12 500 (12 500 000 000 micros) → `1 000 000 000 × 100 000 000 / 12 500 000 000 = 8 000 000` = 8.00 %.

**PRF-033 — Period-over-period metric (backend)**: For each row, the period-over-period performance applies PRF-031/PRF-032 comparing the row's period against the immediately preceding period of the same granularity — the previous month in month view, the previous year in year view. The earliest row in the data span (PRF-040) has no preceding period, so its period-over-period metric is absent (PRF-042); that first period's performance is conveyed by its since-inception metric (PRF-035) instead. In an asset-scoped read it is also absent when the position held nothing on the window's baseline day (PRF-083).

**PRF-034 — Year-to-date metric (backend)**: For each row, the year-to-date performance applies PRF-031/PRF-032 over the span from the start of the row's calendar year (the prior 31 December end value as the start value) to the row's period end, netting all external flows dated within that span. For month rows in the account's first calendar year — where no prior 31 December exists within the account's life — the start value is inception (`0`), so the year-to-date metric equals the since-inception metric for that year and is present; a `0` gain there is a real zero (deposited, nothing moved yet), not an absent baseline. The year-to-date metric is therefore present for every month row and omitted for year rows (PRF-037), except in an asset-scoped read, where it is absent when the position held nothing on the window's baseline day, the prior 31 December (PRF-083).

**PRF-035 — Since-inception metric (backend)**: For each row, the since-inception performance compares the row's period-end value to the total net invested up to that period end (`Σ inflows − Σ outflows` since the account's inception). The inception start value is `0`; the gain is therefore `period_end_value − total_net_invested`, and the percentage uses the Simple Dietz denominator over the full lifetime span.

**PRF-036 — Value-and-percent pairing (frontend)**: The period-over-period column reads "Gain for the period" (French "Gain de la période"). Each of the three metrics (PRF-033, PRF-034, PRF-035) is displayed as a pair — the gain in the account's currency and the percentage. A gain is colour-coded by sign per existing P&L presentation; an absent percentage (PRF-032) renders as "—".

**PRF-037 — Year-to-date column omitted in year view (frontend)**: In year view the year-to-date metric (PRF-034) is exactly equal to the period-over-period metric (PRF-033) for every row, because both use the prior 31 December end value as their start value and net the same in-year flows. The year-to-date column is therefore omitted in year view as redundant; year view shows period-over-period and since-inception only. Month view shows all three.

**PRF-038 — Annualized yield (backend)**: A year row carries the annualized yield of its since-inception performance (PRF-035): `(1 + cumulative)^(1 / years) − 1`, where `cumulative` is the since-inception percentage as a fraction and `years` the days from the earliest in-scope transaction to the row's period end — or to the close date of a closed position (PRF-085) — over 365.25. When `years` is under 1, the cumulative is given as it is, never extrapolated. The power is taken in floating point and rounded to the nearest micro-percent, the one exception to PRF-025's integer intermediates: it is a derived percentage, no money. Its gain is the since-inception gain. It is absent when the since-inception percentage is absent, and when the cumulative is a total loss (`1 + cumulative ≤ 0`). A month row carries none.

### Period Range and Rows (040–049)

**PRF-040 — Data span (backend)**: Rows span from the period containing the account's earliest transaction date through the current period (the present month in month view, the present year in year view). No period precedes the first-transaction period — there is no leading zero-value row; the first-transaction period is the earliest row. A period in which the account holds nothing and has no cash has an end value of `0`.

**PRF-041 — Row ordering (backend)**: Rows are ordered most-recent first (descending by period).

**PRF-042 — Absent baseline renders as "—" (backend + frontend)**: When a metric's comparison baseline does not exist — for example the first period has no preceding period for the period-over-period metric — that metric's gain and percentage are reported as absent and rendered "—". In an asset-scoped read, a period-over-period or year-to-date "—" carries the tooltip "No figure for this period: the holding was not held throughout it, or has no price at its start" — the sentence the Account Details view shows on a windowed figure it does not give, in each language (PRF-083); the whole-account read gives no tooltip.

**PRF-043 — No transactions (backend)**: An account with no transactions has no data span (PRF-040) and produces an empty result; the frontend shows the empty state (PRF-051).

**PRF-044 — Current-year row label (frontend)**: In year view the current year's row reads `{year} (YTD)`, e.g. "2026 (YTD)", in every interface language, since it runs only to today. Every other year row reads its year alone.

### States (050–059)

**PRF-050 — Loading state (frontend)**: While the performance computation is in progress, the page displays a loading skeleton for the table.

**PRF-051 — Empty state (frontend)**: When the account has no transactions (PRF-043), the page shows an explicit empty state indicating there is no performance data yet, with an affordance to add a transaction (consistent with ACD-035).

**PRF-052 — Error state (frontend)**: If the computation fails, the page shows a generic error message and a Retry button that re-triggers the read, consistent with ACD-038.

**PRF-053 — Back navigation (frontend)**: The page provides navigation back to the Account Details view for the same account.

### Reactivity (060–069)

**PRF-060 — Reactivity to data changes (frontend)**: The page re-fetches its data when it receives a `TransactionUpdated`, `AssetPriceUpdated`, or `AccountUpdated` event, since all three can change reconstructed period values (transactions change holdings and flows, prices change valuations, account changes affect its currency). This mirrors the Account Details subscription set (ACD-039, ACD-040, MKT-036).

### Global Value Bridge (070–079)

Each period row decomposes how its end value (PRF-020) was built from the previous period's, reported in the account currency. Unlike the performance metrics (PRF-030–039), which express change as a percentage across a span, the bridge expresses it as **values that occurred within the period**. It applies to both the yearly and the monthly tables.

**PRF-070 — Cash in/out (backend)**: The net external cash flow within the period — deposits minus withdrawals, dated within `[period start, period end]`. Purchases and sales are excluded: they move value between cash and holdings without crossing the account boundary; interest on the cash line is earned, not brought in (PRF-076). Sign-coloured (positive in / negative out). A share exchange is no flow of the account (SHX-026). A Fraction counts as a sale (FRA-022).

**PRF-071 — Asset in/out (backend)**: The value of securities that enter or leave the account in kind within the period, without a cash trade — opening-balance positions valued at their **entry-date** market price (PRF-086; fallback typed cost when unpriced/unrated as of that date). Sign-coloured. A transfer in enters and a transfer out leaves the account in kind, valued as an opening balance is (TRF-026). A share exchange moves nothing in or out of the account (SHX-026).

**PRF-072 — Dividends (backend + frontend)**: Dividend income received within the period (DIV-023). Rendered as a plain account-currency amount.

**PRF-073 — P&L vs n-1 (backend + frontend)**: The investment profit and loss versus the previous period — realized gains on sales, the market revaluation of held positions, and what the account earned in kind or as interest (free shares, interest — PRF-076). Computed as the bridge residual `end value − previous value − cash in/out − asset in/out − dividends`, which by the value decomposition equals exactly that. Sign-coloured (PRF-036).

**PRF-074 — Bridge identity (backend + frontend)**: Every row satisfies, to the cent, `End Value(n) = Previous Value(n-1) + Cash in/out + Asset in/out + Dividends + P&L`. The previous value is the prior period's end value (0 for the first period in the span, PRF-040). The row displays the previous value, the combined In/Out cell (PRF-075), dividends, P&L, and the end value as a left-to-right sum. Since the in/out terms are the net external flow (PRF-076), the row's gain for the period (PRF-033), whenever that gain is present, equals its dividends plus its P&L.

**PRF-075 — Combined In/Out column (frontend)**: The table renders `cash_flow + asset_flow` as a single sign-coloured "In/Out" cell — what the owner brought in or took out within the period, in money or in kind; nothing earned shows there (PRF-076). The backend keeps the two terms separate (the bridge identity PRF-074 and the converted GPF-040 terms are defined on them); the merge is display-only.

**PRF-076 — What is earned is no flow (backend)**: What the account earns is no flow, in money or in kind: free shares (FSD-070), interest on a holding (INT-024) or on the cash line (INT-023) count in no in/out term (PRF-070, PRF-071), and their value lands in the P&L (PRF-073). Cash in/out plus asset in/out is thus the period's windowed net external flow of PRF-030 (PRF-086).

### Asset Scope (080–089)

The performance read optionally narrows to one asset's position within the account. The response shape is unchanged; every figure then describes that single holding instead of the whole account, mirroring the windowed per-holding returns of the Account Details view (ACD-054–057): a period-over-period or year-to-date figure is absent when the position held nothing on the window's baseline day, as the Account Details view gives none for such a window (ACD-057).

**PRF-080 — Optional asset scope (backend)**: `get_account_performance` accepts an optional `asset_id`. When absent, the whole-account behaviour of PRF-010–074 applies unchanged. When present, the yearly and monthly series describe that one asset's position: every downstream figure derives from the account's transactions filtered to that asset.

**PRF-081 — Scoped data span and empty behaviour (backend)**: The scoped data span runs from the period containing the asset's earliest transaction in this account through the current period (PRF-040 applied to the filtered set). An asset with no transactions in this account — including an unknown asset id — has no data span and produces the same empty result as PRF-043; only an unknown account yields not-found (PRF-016).

**PRF-082 — Scoped period end value (backend)**: A scoped row's end value is the position's market value as of the period end: the asset's quantity reconstructed by replaying its transactions dated on or before the period end (PRF-021 semantics), valued at the carry-forward price (PRF-022) and the FX rate as of the period end (FXR-042), or at its cost basis with no recorded price (PRF-022A); an unheld position, or a recorded price with no usable rate, contributes `0`. The cash line is never valued as a position — consistent with the Global Value computation, where cash is a balance, not a priced holding — so a Cash-class scope reports `0` end values; the frontend asset selector does not offer the cash line.

**PRF-083 — Scoped performance metrics (backend)**: The period-over-period, year-to-date, and since-inception metrics (and the year-row annualized yield derived from since-inception) apply the position Simple Dietz of ACD-056 over the scoped span: the external flows of a position are its own `Purchase` (inflow), `Sell` (outflow), and `OpeningBalance` (inflow — entry-date market value in windowed metrics, typed cost in lifetime metrics per PRF-086) transactions — `Deposit`/`Withdrawal` move the account's cash, not the position — and the asset's dividends received within the span are added to the gain (`gain = end_value − start_value − net_flow + dividends`). The percentage is absent when the Dietz denominator is not positive. Baselines follow the unscoped definitions evaluated on the scoped values: the previous period's scoped end value (PRF-033), the prior 31 December scoped value (PRF-034), and inception `0` at the scoped span start (PRF-035). A period-over-period or year-to-date figure is absent when the position held nothing on the window's baseline day — the end of the day before the window opens (bought inside the window, or sold out before it), as ACD-057 has it; since-inception keeps its figure, covering the position's whole life. A write-off is no flow of the position (WOF-023). A transfer in is an inflow and a transfer out an outflow of the position (TRF-027). A share exchange's given side is an outflow of the position given up and its received side an inflow of the position received, each at the value of the shares received on the date — the received side's cost when there is none —, and its cash part an outflow of the position given up at the cash credited (SHX-027). A Fraction counts as a sale (FRA-022).

**PRF-084 — Scoped bridge (backend)**: In a scoped row, `cash_flow` is the net money the position absorbed or released through trades within the period: `Σ Purchase − Σ Sell` (at `total_amount`). `asset_flow` is the in-kind contributions: opening balances at their entry-date market value (PRF-086 — an opening balance has no cash leg). The asset's free shares and interest are earned, no flow of the position: their value lands in its P&L (PRF-076). `dividends` is the asset's dividend income received within the period — income that accrues to the account's cash, not to the position's value, so it stands outside the scoped bridge identity: `pnl = end_value − previous_value − cash_flow − asset_flow`, and every scoped row satisfies `End Value(n) = Previous Value(n-1) + Cash flow + Asset flow + P&L` to the cent. This deviates from the account-wide PRF-074 (whose end value contains the dividend cash); it keeps `pnl` equal to the position's market movement plus realized gains instead of netting the dividend out of it. A management fee remains a non-flow (FEE-071): its drag surfaces via the reduced position value. A transfer in adds to and a transfer out takes from the position's asset in/out, valued as TRF-026 says (TRF-027). A share exchange's sides take from and add to the positions' asset in/out at the value of the shares received — the received side's cost when there is none —, and its cash part counts as a sale's proceeds (SHX-027). A Fraction counts as a sale (FRA-022).

**PRF-085 — Closed-position metric freeze (backend)**: When the scoped position's replayed quantity is `0` as of a row's period end, the row's cumulative metrics — since-inception, year-to-date, and the year-row annualized yield — are computed over the span ending at the **close date** (the date of the last transaction that brought the replayed quantity to zero) instead of the period end. The Simple Dietz weights therefore stop shifting once the position is closed: every subsequent row reports the frozen percentage the position had at close (its gain is already constant by construction). A later row has no year-to-date figure at all once the position held nothing on the window's baseline day (PRF-083); the freeze then shows in since-inception and the annualized yield only. Dividends dated after the close date are excluded from the frozen cumulative metrics — they accrue to the account's cash, not to the closed position. A later purchase reopens the position, and rows from that point resume the period-end span. Period-over-period metrics keep their fixed calendar window and are unaffected.

**PRF-086 — Opening-balance windowed neutrality (backend)**: An `OpeningBalance` brings an existing position into the account; the gains it accrued before entering belong to no tracked period. **Windowed** metrics and the period bridge therefore value its flow at the position's market value as of the entry date (carry-forward price PRF-022, FX rate FXR-042), falling back to the typed cost when no usable price or rate exists as of that date — the entry period is then pnl-neutral and performance counts from entry onward. **Lifetime** metrics (since-inception PRF-035, the per-line since-start return) keep the typed cost, so the pre-account gain stays in lifetime performance. Consequence, by design: the sum of period pnls does not reconcile with the since-inception gain when they differ — the difference is exactly the pre-account gain of positions brought in by an opening balance, attributable to no tracked period. Do not "fix" the reconciliation.

**PRF-087 — Why the lifetime metrics are absent (backend)**: When a row's since-inception percentage is absent because the lifetime Simple Dietz denominator is not positive (PRF-032, PRF-035), the response names a cause. An opening balance in scope recorded with a total cost of 0 takes precedence: the earliest one is named — its account, asset and date — since it brings a position with no net invested amount, whether or not it alone made the denominator non-positive. Without one, the cause is that the net invested amount, weighted by time over the account's life, is not positive. When every since-inception percentage is present, no cause is reported.

**PRF-088 — The absence explained on screen (frontend)**: A since-inception percentage absent for that reason, and the annualized yield of its row, show "—" with an info mark instead of a bare "—"; a persistent note above the table names the cause from PRF-087 — the asset (and, in the global view, the account) and the date of the opening balance to correct, telling the user to enter its value on that date — or the absence of net invested capital. The note follows the response, whatever rows the current view shows, and stays while the cause does; it is not a transient message.

---

## Workflow

```
[Account Details header → "Performance"]
  → Route: /accounts/:id/performance
          │
          ├─ [use_cases/account_performance/: load account (currency)]
          ├─ [load all transactions for the account → derive data span (PRF-040)]
          ├─ [load price history for each held asset (AssetService)]
          │
          ├─ For each period in the span (month or year):
          │     ├─ replay transactions ≤ period end → units held + cash (PRF-021, PRF-023)
          │     ├─ value each holding at most-recent price ≤ period end, else at its cost basis (PRF-022, PRF-022A, PRF-024)
          │     ├─ end_value = cash + Σ holding values (PRF-020)
          │     ├─ net external flow in period = Σ Deposit − Σ Withdrawal (+OpeningBalance) (PRF-030)
          │     └─ gain + Simple Dietz % for period-over-period / YTD / since-inception (PRF-031–035)
          │
          └─ [Frontend: view-mode toggle + (month view) year selector]
             [Core: rows most-recent first (PRF-041)]
             [Frontend: loading / empty / error states (PRF-050–052)]
```

---

## UX Draft

### Entry Point

A "Performance" action in the Account Details header (alongside the existing "Refresh prices" action), per PRF-010.

### Main Component

A full-page table at `/accounts/:id/performance`.

- **Header**: account name, a view-mode toggle (Month / Year, PRF-011), and, in month view, a year selector (PRF-015).
- **Table columns**:
  - Period (month label in month view, year in year view — the current year "2026 (YTD)", PRF-044)
  - Previous value, In/Out, Dividends, P&L vs n-1 (PRF-070–075)
  - End value (account currency)
  - Gain for the period — gain + % (PRF-033, PRF-036)
  - Year-to-date — gain + % _(month view only, PRF-037)_
  - Since inception — gain + %
  - Annualized yield _(year view only)_

### States

- **Loading**: table skeleton (PRF-050).
- **Empty**: "No performance data yet" + Add Transaction affordance (PRF-051).
- **Error**: generic message + Retry (PRF-052).
- **Absent metric**: "—" in the affected gain/% cell (PRF-042, PRF-036); a lifetime percentage absent for a non-positive denominator shows "—" with an info mark, under a persistent note naming the cause (PRF-088). In an asset-scoped read, a period-over-period or year-to-date "—" explains itself on hover (PRF-042).

### User Flow

1. User opens an account and clicks "Performance" in the header.
2. The page opens in the default view (PRF-014): the month view of the current year, unless the year view was last chosen for this account.
3. User reads the bridge (In/Out, dividends, P&L), the end value and the gain for the period / YTD / since-inception figures per row.
4. In month view, the user changes the year via the selector (PRF-015) or switches to year view (PRF-011).
5. Recording a transaction or price elsewhere refreshes the page automatically (PRF-060).

---

## Open Questions

None — all questions have been resolved.
