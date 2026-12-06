# Contract — Demo Portfolio

> Domain: `demo` (beside the contexts, as `agent_connection` — opens an invented portfolio, read-only, in place of the user's)
> Last updated by: `demo-portfolio` spec (DEM-010 to DEM-032A)

> **Error model on the wire**: each command's error serializes as a flat `{ code: "VariantName" }` object. The FE matches on `code`.

---

## Commands

| Command          | Args | Return      | Errors                                                                     |
| ---------------- | ---- | ----------- | -------------------------------------------------------------------------- |
| `get_demo_state` | —    | `DemoState` | _(infallible — reads the portfolio's country and the switch)_              |
| `open_demo`      | —    | `()`        | `NotAvailable` (DEM-011), `AlreadyOpen` (DEM-019), `Unreadable` (DEM-019A) |
| `leave_demo`     | —    | `()`        | `NotOpen` (DEM-019)                                                        |

Traceability:

- `get_demo_state` ← DEM-011 (a demo exists for the portfolio's country: France's alone), DEM-018 (available, open, its date).
- `open_demo` ← DEM-010 (the demo is made by this version, without any network), DEM-012 and DEM-014 (the user's portfolio, empty or not, is not touched), DEM-016 (every read answers from it), DEM-017 (read as of its date). Publishes `DemoOpened`.
- `leave_demo` ← DEM-013 (back to the user's portfolio, in the profile in use). Publishes `DemoLeft`. A launch never starts in the demo (DEM-015).

**While the demo is open**, every command but the reads of the portfolio and those that act
on this computer alone is refused before it runs, with `DemoRefusal`: `{ code: "DemoOpen" }`
(DEM-020 recording, DEM-021 a refresh or a backfill asked in the demo, DEM-022 an export,
DEM-023A the profile in use). Still answered: the reads (DEM-016), from the demo; this
computer's settings — the External provider, the scheduled fetch, AI agents allowed, the
sync (DEM-023, DEM-031) — and a fetch under the `Launch` trigger, which an External
provider just chosen starts for the user's portfolio (MKT-218). An AI agent's call is
refused with the same code (DEM-032).

---

## Shared Types

```rust
struct DemoState {
    available: bool,   // a demo exists for the portfolio's country (DEM-011)
    open: bool,        // the demo is open
    date: String,      // the demo's date, YYYY-MM-DD (DEM-017)
}

// Serialized as `{ code: "VariantName" }`.
enum DemoError {
    NotAvailable,   // DEM-011 — no demo for the portfolio's country
    AlreadyOpen,    // DEM-019
    NotOpen,        // DEM-019
    Unreadable,     // DEM-019A — the user's portfolio stays open
}

// Serialized as `{ code: "DemoOpen" }` — any refused command while the demo is open.
enum DemoRefusal {
    DemoOpen,
}
```

---

## Events

| Event        | Payload |
| ------------ | ------- |
| `DemoOpened` | —       |
| `DemoLeft`   | —       |

---

## Changelog

- 2026-12-06 — Added by `demo-portfolio` (#506): `get_demo_state`, `open_demo`, `leave_demo`; `DemoRefusal` for any command refused while the demo is open; events `DemoOpened`, `DemoLeft`.
