import { describe, expect, it } from "vitest";
import { countriesInFormOrder, countryChoiceOptions, currencyChoiceOptions } from "./choiceOptions";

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

  // ACC-045 (ADR-027) — the form's order over the core's code order: the portfolio's first,
  // then the countries with a list of their own in the lists' order, then the others.
  it("orders the countries as the account form offers them", () => {
    const countries = ["AD", "DE", "ES", "FR", "ZW"];
    const listed = [null, "FR", "DE"];
    expect(countriesInFormOrder(countries, "ES", listed)).toEqual(["ES", "FR", "DE", "AD", "ZW"]);
    expect(countriesInFormOrder(countries, "DE", listed)).toEqual(["DE", "FR", "AD", "ES", "ZW"]);
  });
});
