import { describe, expect, it } from "vitest";
import { firstStepsProgress } from "./firstSteps";

describe("firstStepsProgress", () => {
  // FST-010, FST-014 — the four steps count, the backup's among them.
  it("counts the steps done", () => {
    const steps = { account: true, holdings: false, prices: false, backup: false };
    expect(firstStepsProgress(steps)).toEqual({ done: 1, total: 4 });
    expect(firstStepsProgress({ ...steps, backup: true })).toEqual({ done: 2, total: 4 });
  });
});
