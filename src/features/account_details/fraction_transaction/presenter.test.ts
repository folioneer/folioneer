import { describe, expect, it } from "vitest";
import { formatExactQuantity } from "@/lib/shownFigures";
import { fractionErrorToI18n } from "./presenter";

// FRA-011 / FRA-013A — a Fraction recorded alone refused: both quantities of an oversell,
// else the refusal's own sentence.
describe("fractionErrorToI18n", () => {
  it("says both quantities of an oversell and names any other refusal", () => {
    expect(fractionErrorToI18n({ code: "Oversell", available: "0.25", requested: "0.5" })).toEqual({
      key: "error.Oversell",
      vars: { available: formatExactQuantity("0.25"), requested: formatExactQuantity("0.5") },
    });
    expect(fractionErrorToI18n({ code: "FractionOperationOfAnotherAsset" })).toEqual({
      key: "error.FractionOperationOfAnotherAsset",
    });
  });
});
