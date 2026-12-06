import { describe, expect, it } from "vitest";
import { countryChoiceOptions, currencyChoiceOptions } from "./choiceOptions";

describe("choiceOptions", () => {
  // FXR-129 — "CHF — Swiss franc", in the window's language.
  it("names each currency beside its code", () => {
    expect(currencyChoiceOptions(["CHF"], "en")).toEqual([
      { value: "CHF", label: "CHF — Swiss Franc" },
    ]);
  });

  // ACC-041E — each country by its name, in the core's order.
  it("names each country, in the order given", () => {
    expect(countryChoiceOptions(["DE", "FR"], "fr")).toEqual([
      { value: "DE", label: "Allemagne" },
      { value: "FR", label: "France" },
    ]);
  });
});
