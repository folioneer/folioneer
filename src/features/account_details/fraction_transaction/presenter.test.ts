import { describe, expect, it } from "vitest";
import { formatQuantity } from "@/lib/microUnits";
import { fractionErrorToI18n } from "./presenter";

// FRA-011 / FRA-013A — a Fraction recorded alone refused: both quantities of an oversell,
// else the refusal's own sentence.
describe("fractionErrorToI18n", () => {
  it("says both quantities of an oversell and names any other refusal", () => {
    expect(fractionErrorToI18n({ code: "Oversell", available: "0.25", requested: "0.5" })).toEqual({
      key: "error.Oversell",
      vars: { available: formatQuantity("0.25", 6), requested: formatQuantity("0.5", 6) },
    });
    expect(fractionErrorToI18n({ code: "FractionOperationOfAnotherAsset" })).toEqual({
      key: "error.FractionOperationOfAnotherAsset",
    });
  });
});
