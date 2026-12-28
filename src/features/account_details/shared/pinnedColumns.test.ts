import { describe, expect, it } from "vitest";
import {
  PINNED_ACTIONS_CELL,
  PINNED_ACTIONS_HEADER,
  PINNED_ASSET_CELL,
  PINNED_ASSET_HEADER,
} from "./pinnedColumns";

// #1528 (the validated mock) — the actions column fits the four buttons of a row: 28px each,
// three 2px gaps and the cell's 12px padding on each side make 142px.
describe("pinned columns", () => {
  const width = 148;

  it("gives the actions column room for its four buttons", () => {
    for (const actions of [PINNED_ACTIONS_HEADER, PINNED_ACTIONS_CELL]) {
      expect(actions).toContain(`w-[${width}px]`);
      expect(actions).toContain(`max-w-[${width}px]`);
    }
  });

  it("pins the asset column right after it", () => {
    for (const asset of [PINNED_ASSET_HEADER, PINNED_ASSET_CELL]) {
      expect(asset).toContain(`left-[${width}px]`);
    }
  });
});
