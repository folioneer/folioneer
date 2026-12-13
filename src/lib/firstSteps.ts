import type { FirstSteps } from "@/bindings";

/** FST-010 — how many of the steps are done. */
export function firstStepsProgress(steps: FirstSteps): { done: number; total: number } {
  const states = [steps.account, steps.holdings, steps.prices, steps.backup];
  return { done: states.filter(Boolean).length, total: states.length };
}
