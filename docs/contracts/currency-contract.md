# Contract — Currency

> Domain: `currency`
> Last updated by: `fx-rate` spec, `global-performance` spec, `account` spec (ACC-041A to ACC-041H)

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName", ...payload }` object. The FE matches on `code`. Per-command reachable codes are listed in the "Errors" column. Infrastructure failures surface as `{ code: "DatabaseError" }` (no payload; diagnostic chain preserved server-side via `tracing::error!`), consistent with the `account` and `asset` contracts.
>
> Rust-internal type organization (per-BC enums, serde tagging) is out of scope — this documents the BE↔FE frontier, not Rust internals.
>
> **Wire convention for `rate`**: mutation commands accept `rate: f64` (the human-readable decimal the FE holds); the backend converts to `i64` micros at the IPC boundary per FXR-024 / ADR-001 — mirroring `record_asset_price(price: f64)` in the `asset` contract. Returned `CurrencyRate.rate` is `i64` micros.

---

## Commands

### Currency Pairs

> A `CurrencyPair` is a durable record (FXR-013/014). `declare_currency_pair` is the manual
> "Add pair" path (FXR-054); pairs are also auto-followed from foreign holdings (FXR-013) — that
> path is internal to `use_cases/` and has no distinct FE command (see Notes). `get_currency_pairs`
> feeds the pair-centric Currency Rates view (FXR-051).

| Command                 | Args                                         | Return                     | Errors                                                                                                                                                         |
| ----------------------- | -------------------------------------------- | -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `declare_currency_pair` | `from_currency: String, to_currency: String` | `CurrencyPair`             | `InvalidCurrency { currency }` (FXR-023), `IdentityPair` (FXR-011/023), `DatabaseError` _(FXR-054 — idempotent: an existing pair is returned, not duplicated)_ |
| `get_currency_pairs`    | —                                            | `Vec<CurrencyPairSummary>` | `DatabaseError` _(FXR-051 — empty list when no pair persisted; each pair enriched with its most-recent rate, FXR-035)_                                         |

### Reference Currency

> The currency every cross-account figure is reported in (GPF-011): a portfolio setting
> (FXR-120, FXR-122, FXR-123). Choosing it publishes `ReferenceCurrencyUpdated` (FXR-126).

| Command                  | Args               | Return              | Errors                                                                                                                                     |
| ------------------------ | ------------------ | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `get_reference_currency` | —                  | `ReferenceCurrency` | `DatabaseError` _(FXR-127 — EUR until chosen, FXR-122; a malformed stored value reads as EUR)_                                             |
| `set_reference_currency` | `currency: String` | `()`                | `InvalidCurrency { currency }` (FXR-123), `DatabaseError` _(FXR-120 — replaces the value; FXR-126 — publishes `ReferenceCurrencyUpdated`)_ |

### Portfolio Country

> The country an account without its own takes (ACC-041A): a portfolio setting,
> France until one is set; a malformed stored value reads as France. The
> window reads it, with its choices, through the `account` contract's `get_wrapper_lists`
> (ACC-041E); the setting stays the `currency` context's, beside the reference currency (FXR-120). Set from the window only
> (ACC-041G).

| Command                 | Args              | Return | Errors                                                                                                                                                                                                                                      |
| ----------------------- | ----------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `set_portfolio_country` | `country: String` | `()`   | `InvalidCountry { country }` (ACC-041C), `DatabaseError` _(ACC-041A — replaces the value; ACC-041D — the country already chosen changes nothing; ACC-041H — France chosen first is stored; ACC-041B — publishes `PortfolioCountryUpdated`)_ |

### Currency Rates

> `record_currency_rate` upserts by `(from_currency, to_currency, date)`, latest-write-wins
> regardless of source (FXR-025, ADR-012), and sets `source = Manual` (FXR-101). It **ensures the
> pair exists** before writing (FXR-013 ergonomics) — recording a rate for a not-yet-declared pair
> is accepted and persists the pair as a side-effect; no separate declare call is required.
> `update_currency_rate` and `delete_currency_rate` mirror the `asset` contract's
> `update_asset_price` / `delete_asset_price` shapes (same-date edit = in-place overwrite; changed
> date = delete-old + upsert-new); neither ever removes the pair (FXR-014).

| Command                          | Args                                                                                                 | Return              | Errors                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| -------------------------------- | ---------------------------------------------------------------------------------------------------- | ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `record_currency_rate`           | `from_currency: String, to_currency: String, date: String, rate: f64`                                | `CurrencyRate`      | `NotPositive` (FXR-021), `NonFinite` (FXR-021), `DateInFuture` (FXR-022), `InvalidDateFormat { date }` (FXR-022), `InvalidCurrency { currency }` (FXR-023), `IdentityPair` (FXR-011/023), `DatabaseError`, `RateOutOfRange` (FXR-021)                                                                                                                                                                                                        |
| `update_currency_rate`           | `from_currency: String, to_currency: String, original_date: String, new_date: String, new_rate: f64` | `()`                | `RateNotFound { from_currency, to_currency, date }` (FXR-052), `NotPositive` (FXR-021), `NonFinite` (FXR-021), `DateInFuture` (FXR-022), `InvalidDateFormat { date }` (FXR-022), `DatabaseError` _(a pair that is no pair answers `RateNotFound`: the rate to change is looked up first)_, `RateOutOfRange` (FXR-021)                                                                                                                        |
| `delete_currency_rate`           | `from_currency: String, to_currency: String, date: String`                                           | `()`                | `RateNotFound { from_currency, to_currency, date }` (FXR-053), `DatabaseError`                                                                                                                                                                                                                                                                                                                                                               |
| `get_currency_rates`             | `from_currency: String, to_currency: String`                                                         | `Vec<CurrencyRate>` | `DatabaseError` _(FXR-050 — ordered by `date` descending; empty list for an unknown pair, never NotFound)_                                                                                                                                                                                                                                                                                                                                   |
| `backfill_currency_rate_history` | —                                                                                                    | `u32`               | `ProviderUnreachable`, `DatabaseError` _(FXR-110–114, "Update rates" — ensures the pairs of active foreign holdings (FXR-071), then a dated daily series for all persisted pairs, from seven days before the earliest transaction date across accounts through today; returns rows written; zero when nothing anchors the range. Implemented by `use_cases/market_data/rate_history_backfill` with its own flat `RateHistoryBackfillError`)_ |
| `refresh_currency_rates`         | —                                                                                                    | `()`                | `DatabaseError` _(FXR-075 — the launch rate refresh: ensures the pairs of active foreign holdings, then records the current rate of every persisted pair; a provider failure is silent (FXR-070/073). Implemented by `use_cases/market_data/rate_refresh` with its own flat `RateRefreshError`)_                                                                                                                                             |

---

## Shared Types

```rust
// The reference currency with what it may be set to (FXR-127).
struct ReferenceCurrency {
    currency: String,        // the currency the portfolio is reported in (GPF-011, FXR-122)
    choices: Vec<String>,    // every ISO 4217 code, in code order (FXR-127)
}

// A directed currency pair the system follows (FXR-013/014). Durable; (from, to) unique; from != to.
struct CurrencyPair {
    from_currency: String,   // ISO 4217 source currency (e.g. "USD")
    to_currency: String,     // ISO 4217 target currency (e.g. "EUR")
}

// One dated rate observation for a pair (FXR entity). Unique by (from_currency, to_currency, date).
struct CurrencyRate {
    from_currency: String,        // ISO 4217 source currency
    to_currency: String,          // ISO 4217 target currency
    date: String,                 // ISO 8601 date YYYY-MM-DD
    rate: i64,                    // micros: units of to_currency per 1 from_currency (FXR-010, ADR-001)
    source: CurrencyRateSource,   // provenance (FXR-100); metadata only, never precedence (ADR-012)
}

// CurrencyRateSource (FXR-100) — text discriminant matching the variant name, like AssetPriceSource.
enum CurrencyRateSource {
    Manual,        // a write the owner makes (record/update) — FXR-101
    Frankfurter,   // Frankfurter fetch tier — FXR-102
    Ecb,           // ECB XML fallback fetch tier — FXR-102
    Agent,         // recorded by an AI agent the owner allowed — FXR-103, AGT-104
}

// Row returned by get_currency_pairs (FXR-051): a pair enriched with its most-recent rate
// (resolved per FXR-035). The latest_* fields are None for a pair that has no rate yet.
struct CurrencyPairSummary {
    from_currency: String,
    to_currency: String,
    latest_rate: Option<i64>,                  // micros; most-recent CurrencyRate.rate; None when no rate recorded
    latest_rate_date: Option<String>,          // ISO date of the most-recent rate; None when latest_rate is None
    latest_rate_source: Option<CurrencyRateSource>, // provenance of the most-recent rate; None when latest_rate is None
}
```

---

## Events

### Published

| Event                      | Payload | Rule                                                                                                                                                                                   |
| -------------------------- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CurrencyRateUpdated`      | —       | FXR-026 (record), FXR-052 (edit), FXR-053 (delete), FXR-074 (fetch), AGT-104 (an AI agent's write) — bare signal, discriminant `"CurrencyRateUpdated"`, published by the `currency` BC |
| `CurrencyPairUpdated`      | —       | FXR-054 (declare) — bare signal, discriminant `"CurrencyPairUpdated"`, published by the `currency` BC                                                                                  |
| `ReferenceCurrencyUpdated` | —       | FXR-126 (choose) — bare signal, discriminant `"ReferenceCurrencyUpdated"`, published by the `currency` BC                                                                              |
| `PortfolioCountryUpdated`  | —       | ACC-041B (set) — bare signal, discriminant `"PortfolioCountryUpdated"`, published by the `currency` BC                                                                                 |

### Subscribed (frontend re-fetch triggers)

| Event                      | Payload | Rule                                                                                                                                                                                                     |
| -------------------------- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CurrencyRateUpdated`      | —       | FXR-036 — Currency Rates view re-fetches; **also** consumed by the `account` domain's account details view and accounts list (cross-contract wiring, see Notes)                                          |
| `CurrencyPairUpdated`      | —       | FXR-056 — Currency Rates view re-fetches its pair list                                                                                                                                                   |
| `ReferenceCurrencyUpdated` | —       | FXR-126 — the accounts list re-reads its summaries and portfolio total; the global performance view re-reads; the app store re-reads the currency the new-account and new-asset forms start in (FXR-128) |
| `PortfolioCountryUpdated`  | —       | DEM-011 — the app store re-reads whether a demo is offered; ACC-041B — the accounts list and the account forms read the wrapper lists again                                                              |

---

## Notes

- **Valuation effect is not a command.** Lifting the currency-mismatch guards (FXR-030–042) changes how `use_cases/portfolio/account_details/` and `use_cases/performance/account_performance/` value foreign holdings by consuming an injected currency-rate service (B18/B24). It rides the **existing** `account` contract's `get_account_details` / `get_account_summaries` / `get_account_performance` — **no new command and no change to the `account` contract's command list**. The planner wires the use cases to a `currency` service; this introduces no FE-visible command here.
- **Cross-contract event wiring (FXR-036/037).** `CurrencyRateUpdated` is also in the `account` contract's _Subscribed_ events table: the account details view and the accounts list read again on it.
- **Auto-follow (FXR-013, FXR-015) has no command of its own.** A foreign holding's pair, and each account's pair to the reference currency, is ensured inside `refresh_currency_rates` and `backfill_currency_rate_history` (FXR-071). Apart from those, the only command that creates a pair is `declare_currency_pair` (FXR-054).
- **Rate refresh (FXR-070–076) is its own command.** The frontend calls `refresh_currency_rates` once at launch (FXR-075) and `backfill_currency_rate_history` from "Update rates" (FXR-110); the price fetch tasks fetch no rate, and no in-flight guard covers rates (FXR-076).

---

## Changelog

- 2026-12-25 — #1413 (FXR-111): `backfill_currency_rate_history` starts seven days before the earliest transaction. No signature changed.
- 2026-12-24 — #1264: the performance use cases sit under `use_cases/performance/`; the path of its note follows. No signature changed.
- 2026-12-23 — #1033 (ACC-041H): `set_portfolio_country` stores and announces a first choice of France. No signature changed.
- 2026-12-22 — #1263: the account, asset and profile use cases sit under `use_cases/portfolio/`; the paths of their notes follow. No signature changed.
- 2026-12-21 — #1265: the price and rate use cases sit under `use_cases/market_data/`; the paths of their notes follow. No signature changed.
- 2026-12-13 — #1044 (ACC-041B): the accounts list and the account forms read again on `PortfolioCountryUpdated`. No signature changed.
- 2026-12-12 — #1080: the rules of multi-device sync leave this contract. No signature changed.
- 2026-12-12 — #1077: sync leaves the window — the `SyncCompleted` event is removed.
- 2026-12-06 — #505 (ACC-041A to ACC-041G): `set_portfolio_country`, `CurrencyError` gains `InvalidCountry`, event `PortfolioCountryUpdated`.
- 2026-11-28 — #887 (FXR-100, FXR-103): `CurrencyRateSource` gains `Agent`, the source of a rate an AI agent records (AGT-104); it reaches the window through `get_currency_rates` and `get_currency_pairs` (`latest_rate_source`). No command changed.
- 2026-11-07 — #748 (FXR-021, SYN-034): `CurrencyError` gains `RateOutOfRange`, a rate above a trillion, refused by `record_currency_rate` and `update_currency_rate`.
- 2026-10-18 — TODO-032 (FXR-120–129): `get_reference_currency`, `set_reference_currency`, type `ReferenceCurrency`, event `ReferenceCurrencyUpdated`.
- 2026-10-18 — TODO-032 (FXR-015): the rate commands also ensure each account's pair to the reference currency. No signature changed.
- 2026-10-10 — DEBT-096: read against the code. `update_currency_rate` no longer lists `InvalidCurrency` and `IdentityPair`: the rate is looked up first, so such a pair answers `RateNotFound`. The note on `CurrencyRateUpdated` says who reads again on it.
- 2026-09-25 — TODO-042 (FXR-071, FXR-074–077, FXR-110–114): `refresh_currency_rates` added (launch rate refresh, every build); `backfill_currency_rate_history` backs "Update rates", ensures holding pairs first and publishes one `CurrencyRateUpdated` when it wrote a rate; the price fetch tasks no longer fetch rates
- 2026-09-19 — SYN-064 amended: applied pairs, rates and removals raise no event of their own (`CurrencyPairUpdated` / `CurrencyRateUpdated` are published by local writes only); the Currency Rates view subscribes to `SyncCompleted`
- 2026-09-12 — `CurrencyPairUpdated` event (FXR-056): published by `declare_currency_pair`, `apply_currency_pair` and an applied pair removal (SYN-064); the Currency Rates view subscribes to it instead of the bare `SyncCompleted` marker
- 2026-07-14 — Added by `fx-rate` spec (FXR-110–114): `backfill_currency_rate_history` (historical dated-series download); `CurrencyError` gains `ProviderUnreachable`
- 2026-06-01 — Added by `fx-rate` spec (FXR): `declare_currency_pair`, `record_currency_rate`, `update_currency_rate`, `delete_currency_rate`, `get_currency_pairs`, `get_currency_rates`; types `CurrencyPair`, `CurrencyRate`, `CurrencyRateSource`, `CurrencyPairSummary`; event `CurrencyRateUpdated`. First contract for the new `currency` bounded context. Valuation effect (FXR-030–042) and provider fetch (FXR-070–083) introduce **no** command — they ride existing `account`/`asset` surfaces internally (see Notes).
