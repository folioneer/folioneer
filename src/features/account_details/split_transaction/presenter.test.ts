import { describe, expect, it } from "vitest";
import type { AccountError } from "@/bindings";
import de from "@/i18n/locales/de/common.json";
import en from "@/i18n/locales/en/common.json";
import fr from "@/i18n/locales/fr/common.json";
import {
  splitDraftProblemToI18n,
  splitErrorToI18n,
  splitFractionErrorToI18n,
  splitMarkErrorToI18n,
} from "./presenter";

describe("splitMarkErrorToI18n (MKT-237)", () => {
  const said: AccountError[] = [
    { code: "SplitNotUnrecorded" },
    { code: "SplitNotMarked" },
    { code: "AccountNotFound", account_id: "acc-1" },
    { code: "InvalidDate" },
    { code: "DatabaseError" },
  ];

  it.each(said)("says $code in its own words", (error) => {
    expect(splitMarkErrorToI18n(error)).toEqual({ key: `error.${error.code}` });
  });

  it("says any other refusal as an unknown error", () => {
    expect(splitMarkErrorToI18n({ code: "ClosedPosition" })).toEqual({ key: "error.Unknown" });
  });
});

describe("splitErrorToI18n (#1200)", () => {
  const said = (locale: unknown, key: string) =>
    key
      .split(".")
      .reduce<unknown>((node, part) => (node as Record<string, unknown>)?.[part], locale);

  it.each([
    ["AmountOutOfRange", "split.error_factor_too_large"],
    ["QuantityOutOfRange", "split.error_quantity_too_large"],
    ["UnitPriceOutOfRange", "split.error_average_price_too_large"],
    // SPL-012 — nothing held on the split's date is not a sale's refusal.
    ["ClosedPosition", "split.error_nothing_held"],
  ] as const)("says %s in the split's words, in the three languages", (code, key) => {
    expect(splitErrorToI18n({ code })).toEqual({ key });
    for (const locale of [en, fr, de]) expect(said(locale, key)).toEqual(expect.any(String));
  });
});

describe("splitDraftProblemToI18n (SPL-012)", () => {
  it("says nothing held on the date in the split's words", () => {
    expect(splitDraftProblemToI18n({ code: "ClosedPosition" })).toEqual({
      key: "split.error_nothing_held",
    });
  });

  it("says any other problem of the draft as every form does", () => {
    expect(splitDraftProblemToI18n({ code: "DateMissing" })).toEqual({
      key: "transaction.error_validation_date",
    });
  });
});

describe("splitFractionErrorToI18n (FRA-025)", () => {
  // SPL-012 — the Fraction's preview is the split's too: never a sale's sentence.
  it("says nothing held on the date in the split's words", () => {
    expect(splitFractionErrorToI18n({ code: "ClosedPosition" })).toEqual({
      key: "split.error_nothing_held",
    });
  });

  it.each(["QuantityOutOfRange", "UnitPriceOutOfRange"] as const)(
    "never blames the ratio for the Fraction's %s",
    (code) => {
      expect(splitFractionErrorToI18n({ code })).toEqual({ key: `error.${code}` });
    },
  );
});
