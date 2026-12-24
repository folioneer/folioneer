import "@testing-library/jest-dom/vitest";
import { vi } from "vitest";

// Stub the Tauri runtime globally. `bindings.ts` imports `invoke`/`Channel` at
// module load and `lib/logger.ts` chains `.catch()` on every `invoke` call, so
// the mock must return a Promise — `vi.fn()` returning `undefined` would crash.
// Tests that need a typed `invoke` mock can override this via per-file
// `vi.mock("@tauri-apps/api/core", ...)`.
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve()),
  Channel: vi.fn(),
}));

// jsdom lays nothing out, and a searchable list draws the entries in sight only: without a
// height it would draw none. Its list is given room for every entry a test offers.
Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
  configurable: true,
  get(this: HTMLElement) {
    const role = this.getAttribute("role");
    return role === "listbox" ? 10_000 : role === "option" ? 36 : 0;
  },
});
