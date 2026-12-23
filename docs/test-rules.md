# Testing Strategy

## Overview

| Tier                    | What                                | Location                                                             | Mocks?                        |
| ----------------------- | ----------------------------------- | -------------------------------------------------------------------- | ----------------------------- |
| Frontend                | Component and hook behavior         | colocated `*.test.ts(x)` next to the file                            | Gateway mocked                |
| BE Tier 1 — Unit        | Domain and service logic            | sibling `<file>_tests.rs`                                            | At the boundaries only        |
| BE Tier 2 — Repository  | SQL queries and persistence         | sibling `<file>_tests.rs`                                            | None — real in-memory SQLite  |
| BE Tier 3 — Integration | Use cases, spec-driven flows        | `src-tauri/tests/` (separate binary)                                 | The outside only              |
| BE Golden               | Pinned figures of a fixed portfolio | `src-tauri/tests/golden_portfolio.rs` + `tests/golden/expected.json` | None — real services + SQLite |
| Tier 4 — E2E            | WebDriver UI flows                  | `e2e-rules.md` (ephemeral DB, B36)                                   | None                          |

Run checks before committing:

```bash
npm run test                   # Frontend (Vitest)
cargo test --manifest-path src-tauri/Cargo.toml   # Backend (Rust)
<your-check-command>           # Full check: lint + type-check + tests
```

### What gets no test, in any layer

- A trivial getter or constructor: it returns what it was given, it does not panic
- The structure of a screen alone
- A line run without checking a behaviour: an empty input that comes back empty, a call with no assertion
- A test helper
- Anything written only to lift the coverage figure. The floors (`coverage-gates.json`) are fixed by the owner; a figure above them asks for nothing

---

## Frontend Testing (Vitest + React Testing Library)

### What to test

Test **behavior**, not implementation:

- State transitions triggered by user actions (auto-fill, reset after submit, type switching)
- Gateway call arguments — correct command, correct params, correct order
- Success and error handling — snackbar shown, form reset, modal closed
- Async flows — loading, race conditions, late-resolving promises

### Mocking gateway modules

Always mock at the **module level** with `vi.mock`, before importing the hook under test. Use `vi.hoisted` for mocks that need to be referenced in setup callbacks.

```ts
import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

// 1. Mock gateway modules before importing the hook
vi.mock("../gateway", () => ({
  fetchItems: vi.fn(),
}));

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => ({ showSnackbar: vi.fn() }),
}));

// 2. Import mocked modules for typed access
import * as gateway from "../gateway";
import { useMyHook } from "./useMyHook";
```

For mocks that are referenced inside `beforeEach` or test bodies, use `vi.hoisted`:

```ts
const mockToastShow = vi.hoisted(() => vi.fn());

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  toastService: { show: mockToastShow, subscribe: vi.fn(() => vi.fn()) },
}));
```

### Seeding Zustand store

Inject store state directly in `beforeEach`:

```ts
import { useCacheStore } from "@/infra/cache/useCacheStore";

beforeEach(() => {
  vi.clearAllMocks();
  useCacheStore.setState({
    items: [{ id: "item-1", name: "Example item" }],
  });
});
```

### Testing hooks with renderHook

**CRITICAL — Stable references required.**

Never create objects or functions inside the `renderHook` callback. The callback runs on every render; inline factories produce a new reference each time. If that value is a `useEffect` dependency, the effect fires on every render → infinite loop → OOM crash.

```ts
// ❌ BAD — new object reference on every render → infinite loop
const { result } = renderHook(() => useMyHook(makeItem(), vi.fn()));

// ✅ GOOD — stable reference, effect fires once
const item = makeItem();
const onClose = vi.fn();
const { result } = renderHook(() => useMyHook(item, onClose));
```

### Today's date

A test that expects today's date takes it as the code does: `todayIso()` (`@/ui/format/date`), the day on this computer. `new Date().toISOString()` is the day in UTC: away from UTC it differs for part of every day, and the test fails there while CI, in UTC, passes. A test that needs a given day fixes the clock (`vi.useFakeTimers()` and `vi.setSystemTime(...)`).

### `beforeEach` takes a block body

Vitest runs a function `beforeEach` returns as the test's teardown: `beforeEach(() =>
mock.mockReset())` returns the mock, which runs once more after the test (a rejecting one
then fails it). Write `() => { mock.mockReset(); }` whenever the call returns anything.

### Async patterns

Use `waitFor` to wait for async state to settle, `act` to trigger synchronous actions:

```ts
it("loads data on mount", async () => {
  vi.mocked(gateway.fetchItems).mockResolvedValue({
    success: true,
    data: ["item-1"],
  });

  const item = makeItem();
  const { result } = renderHook(() => useMyHook(item, vi.fn()));

  await waitFor(() => expect(result.current.items).toEqual(["item-1"]));
});

it("resets state when type changes", async () => {
  const { result } = renderHook(() => useMyForm());

  await waitFor(() => expect(gateway.fetchItems).toHaveBeenCalled());

  act(() => result.current.handleTypeChange("OTHER"));

  expect(result.current.selectedItem).toBe("");
});
```

For testing race conditions (value resolves after a user action):

```ts
it("assigns value reactively when fetch resolves late", async () => {
  let resolve!: (v: { success: true; data: string }) => void;
  vi.mocked(gateway.fetchItems).mockReturnValue(
    new Promise((r) => {
      resolve = r;
    }),
  );

  const { result } = renderHook(() => useMyForm());

  act(() => result.current.handleTypeChange("OTHER"));
  expect(result.current.selectedItem).toBe(""); // not yet resolved

  await act(async () => resolve({ success: true, data: "default-item" }));

  expect(result.current.selectedItem).toBe("default-item");
});
```

### Verifying gateway calls

Check that the correct command is called with the correct arguments:

```ts
expect(gateway.updateItem).toHaveBeenCalledWith("item-id-1", "2026-03-10", [
  "group-1",
]);
expect(gateway.deleteItem).not.toHaveBeenCalled();
```

---

## Backend Testing (Rust)

Three distinct tiers, each with a clear purpose and location.

A file's unit tests are in its sibling `<file>_tests.rs` (TE-8 of daneel's common rules).
A module still inline stays until its file is split or its tests are moved; no file gains
one (the `Common rules` check).

---

### Tier 1 — Unit tests (domain and services)

**Location:** the sibling `<file>_tests.rs` of the domain module or the service.

**Purpose:** Test the domain's rules, and a service over a mocked repository.

A mock stands only at a boundary (TE-3): the database (a repository trait), the network (a
provider), the clock, the file system and, except TE-3, the operating system's scheduler. A
service is never mocked, so a use case's tests are Tier 3's, except TE-9 for a failure that
carries a rule (FEE-049): it may be tested beside its code, over the real services and a
database that refuses the write. What a use case only computes (a private or pure function) is
tested beside it too. The use-case tests already beside their code stay; a new one goes to
Tier 3. `AssetServiceContract` is still mocked in places; no test adds a mock of it.

**Use mockall** (`#[cfg_attr(test, mockall::automock)]` on the repository's trait):

```rust
#[tokio::test]
async fn an_item_is_created_with_its_value() {
    let mut repo = MockItemRepository::new();
    repo.expect_create()
        .returning(|name, value| {
            Item::new(name, value)
        });

    let service = ItemService::new(Arc::new(repo));
    let item = service.create("example".to_string(), 100).await.unwrap();

    assert_eq!(item.value, 100);
}
```

**What to test:**

- Service logic: correct values returned, correct state transitions
- Error propagation: repository failures bubble up correctly
- Domain factory methods: validation rules enforced (`new()`, `with_id()`)

---

### Tier 2 — Repository tests (real SQLite)

**Location:** the sibling `<file>_tests.rs` of the repository.

**Purpose:** Verify SQL queries and persistence behavior. No mocking — uses a real in-memory `SqlitePool` with migrations applied.

```rust
use super::*;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

async fn make_pool() -> SqlitePool {
    let opts = SqliteConnectOptions::new().in_memory(true).foreign_keys(false);
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap()
        .tap_mut(|p| sqlx::migrate!("./migrations").run(p))
}

#[tokio::test]
async fn a_created_item_is_read_back() {
    let pool = make_pool().await;
    let repo = SqliteItemRepository::new(pool);
    let item = repo.create("example", 100).await.unwrap();
    let found = repo.find_by_id(&item.id).await.unwrap().unwrap();
    assert_eq!(found.name, "example");
}
```

**What to test:**

- CRUD correctness: insert → read round-trip
- Constraint enforcement: duplicate key, foreign key
- Query filters: find-by-X returns correct rows
- Soft-delete behavior: deleted rows excluded from reads

---

### Tier 3 — Integration / spec tests (full flow)

**Location:** `src-tauri/tests/` directory (separate Rust test binary — only public API visible).

**Purpose:** Test the use cases, spec-driven, across the services and repositories they join: the real services over a real in-memory SQLite, the data recorded through those services. Except TE-1, the outside is mocked, by a type written in the test: the network (a provider), the clock, the file system, the scheduler.

`tests/common/portfolio.rs` builds the services as the application does and records the usual data; it can also damage a table or refuse a write, for what a use case does when the database fails:

```rust
#[path = "common/portfolio.rs"]
mod portfolio;

#[tokio::test]
async fn an_asset_still_held_is_not_archived() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let stock = p.stock("ACM", "EUR").await;
    p.opened(&account, &stock, "2024-01-02", 10, 50).await;
    // … the use case over `p.services`, then what the portfolio became
}
```

**What to test:**

- Every use case, whether it joins several contexts or not
- Spec business rules: invariants enforced across the full stack

**Key constraint:** `tests/` can only access public API. Assert the state left through `p.services` — do not access private fields.

---

### Tier 4 — E2E (WebDriver UI flows)

**Location:** `e2e/` tests driving the full app through WebDriver.

**Purpose:** Validate UI flows end-to-end against an ephemeral database (per B36).

See [`e2e-rules.md`](e2e-rules.md) for the full rule set (E1–E10) — selector discipline, React controlled-input helpers, locale-formatted date pickers, deterministic test values.

---

### Running backend tests

```bash
cd src-tauri
cargo test                     # All tests
cargo test {filter}            # Filter by name
cargo test -- --nocapture      # Show println! output
RUST_BACKTRACE=1 cargo test    # With backtraces
```
