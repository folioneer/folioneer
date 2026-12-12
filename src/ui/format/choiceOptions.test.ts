import { describe, expect, it } from "vitest";
import {
  countriesInFormOrder,
  countryChoiceOptions,
  currencyChoiceOptions,
  sortedByName,
} from "./choiceOptions";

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

  // #1074 — a picker's entries by name in the window's language: case and accents ignored.
  it("sorts a picker's entries by name, case and accents ignored", () => {
    const names = ["LDDS", "épargne", "Compte", "Zèbre", "assurance"];
    expect(sortedByName(names, (name) => name, "fr")).toEqual([
      "assurance",
      "Compte",
      "épargne",
      "LDDS",
      "Zèbre",
    ]);
  });

  // #1074 — numbers in a name are read as numbers: "PEA 2" before "PEA 10".
  it("reads the numbers in a name as numbers", () => {
    expect(sortedByName(["PEA 10", "PEA 2"], (name) => name, "en")).toEqual(["PEA 2", "PEA 10"]);
  });

  // #1074 — two entries of one name keep the order given, and the input is left as it was.
  it("keeps the order given for entries of one name", () => {
    const entries = [
      { id: "b", name: "Livret" },
      { id: "a", name: "livret" },
      { id: "c", name: "Action" },
    ];
    expect(sortedByName(entries, (entry) => entry.name, "fr").map((entry) => entry.id)).toEqual([
      "c",
      "b",
      "a",
    ]);
    expect(entries.map((entry) => entry.id)).toEqual(["b", "a", "c"]);
  });
});
