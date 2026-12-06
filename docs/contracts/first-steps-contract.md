# Contract — First Steps

> Domain: `first_steps` (a use case reading the accounts, the assets' prices and the External provider chosen on this computer; no aggregate of its own)
> Last updated by: `first-steps` spec (FST-010 to FST-022)

---

## Commands

| Command           | Args | Return       | Errors                                                                 |
| ----------------- | ---- | ------------ | ---------------------------------------------------------------------- |
| `get_first_steps` | —    | `FirstSteps` | _(infallible — FST-022: a part that cannot be read counts as not met)_ |

Traceability:

- `get_first_steps` ← FST-010 (each step read), FST-011 (an account in the profile in use), FST-012 (a transaction in one of its accounts), FST-013 (an External provider chosen, or a price recorded), FST-014 (no backup step while backups cannot be saved), FST-020 (never stored, read each time), FST-021 (the user's portfolio, also while the demo is open: answered outside the demo's guard), FST-022.

The window keeps whether its entry was hidden or finished, on this computer; the core records
nothing for a step.

---

## Shared Types

```rust
struct FirstSteps {
    account: bool,          // FST-011
    holdings: bool,         // FST-012
    prices: bool,           // FST-013
    backup: Option<bool>,   // FST-014 — None while the application cannot save a backup
}
```

---

## Events

None published.

---

## Changelog

- 2026-12-06 — Added by `first-steps` (#1030): `get_first_steps`, `FirstSteps`.
