import { describe, expect, it } from "vitest";
import de from "@/i18n/locales/de/common.json";
import en from "@/i18n/locales/en/common.json";
import fr from "@/i18n/locales/fr/common.json";
import { updateAssetErrorToI18n } from "./presenter";

describe("updateAssetErrorToI18n", () => {
  // AST-042 — why the currency cannot change is said, in every language of the application.
  it("ast_042 says in the form's words, in the three languages, that the currency stays", () => {
    expect(updateAssetErrorToI18n({ code: "CurrencyNotEditable" })).toEqual({
      key: "asset.edit_error_currency_kept",
    });
    for (const locale of [en, fr, de]) {
      expect(locale.asset.edit_error_currency_kept).toEqual(expect.any(String));
    }
  });

  it("says any other refusal as the assets' forms do", () => {
    expect(updateAssetErrorToI18n({ code: "Archived" })).toEqual({ key: "error.Archived" });
    expect(updateAssetErrorToI18n({ code: "InvalidCurrency", currency: "EU" })).toEqual({
      key: "error.InvalidCurrency",
      vars: { currency: "EU" },
    });
  });
});
