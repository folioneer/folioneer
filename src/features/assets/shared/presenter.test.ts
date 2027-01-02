import { describe, expect, it } from "vitest";
import type { Asset, AssetInvalidReason, AssetKind } from "@/bindings";
import de from "@/i18n/locales/de/common.json";
import en from "@/i18n/locales/en/common.json";
import fr from "@/i18n/locales/fr/common.json";
import {
  type AssetFields,
  assetKindLabelKey,
  assetKindSaysKey,
  assetMutationErrorToI18n,
  assetRefusalToI18n,
  currencyLabelKey,
  fieldErrorsToShow,
  formatAssetClass,
  presentHeld,
  presentOtherListings,
  referenceLabelKey,
} from "./presenter";

describe("formatAssetClass", () => {
  // Identity t — lets us verify which i18n key is dispatched without a real i18n setup
  const t = (key: string) => key;

  // WEB-031 — compound class names map to their i18n keys
  it("maps compound class names to their i18n keys", () => {
    expect(formatAssetClass("RealEstate", t)).toBe("asset.class.RealEstate");
    expect(formatAssetClass("MutualFunds", t)).toBe("asset.class.MutualFunds");
    expect(formatAssetClass("DigitalAsset", t)).toBe("asset.class.DigitalAsset");
  });

  // WEB-031 — single-word and abbreviation classes map to their i18n keys
  it("maps single-word and abbreviation classes to their i18n keys", () => {
    expect(formatAssetClass("Cash", t)).toBe("asset.class.Cash");
    expect(formatAssetClass("Bonds", t)).toBe("asset.class.Bonds");
    expect(formatAssetClass("ETF", t)).toBe("asset.class.ETF");
    expect(formatAssetClass("ETP", t)).toBe("asset.class.ETP");
    expect(formatAssetClass("Stocks", t)).toBe("asset.class.Stocks");
    expect(formatAssetClass("Derivatives", t)).toBe("asset.class.Derivatives");
  });

  // Exhaustiveness — all 9 AssetClass variants dispatch to distinct non-empty keys
  it("covers all 9 AssetClass variants with distinct non-empty keys", () => {
    const all = [
      "Cash",
      "Bonds",
      "RealEstate",
      "MutualFunds",
      "ETF",
      "ETP",
      "Stocks",
      "DigitalAsset",
      "Derivatives",
    ] as const;
    const keys = all.map((c) => formatAssetClass(c, t));
    expect(keys.every((k) => k.trim().length > 0)).toBe(true);
    expect(new Set(keys).size).toBe(9);
  });
});

// F27 layer-3 presenter — exhaustive variant coverage. Each test pairs a code with
// its expected i18n key + vars; new variants added to the typed union without a
// presenter case will fail compile, not silently regress.
describe("assetMutationErrorToI18n", () => {
  // AST-032 — the refusal of an asset that already exists names it.
  it("AssetAlreadyExists names the existing asset", () => {
    expect(
      assetMutationErrorToI18n({
        code: "AssetAlreadyExists",
        existing_id: "a1",
        existing_name: "ASML Holding",
      }),
    ).toEqual({ key: "error.AssetAlreadyExists", vars: { existing_name: "ASML Holding" } });
  });

  // AST-041 — when the existing asset is known, the refusal says what tells it apart.
  it("AssetAlreadyExists adds the reference, exchange and currency of a known asset", () => {
    const existing = {
      id: "a1",
      name: "ASML Holding",
      reference: "ASML",
      exchange: { code: "XAMS", label: "Euronext Amsterdam" },
      currency: "EUR",
    } as Asset;
    expect(
      assetMutationErrorToI18n(
        { code: "AssetAlreadyExists", existing_id: "a1", existing_name: "ASML Holding" },
        [existing],
      ),
    ).toEqual({
      key: "error.AssetAlreadyExists",
      vars: { existing_name: "ASML Holding (ASML · Euronext Amsterdam · EUR)" },
    });
  });

  it("AssetNotFound maps to its flat key (id payload not surfaced)", () => {
    expect(assetMutationErrorToI18n({ code: "AssetNotFound", id: "asset-1" })).toEqual({
      key: "error.AssetNotFound",
    });
  });

  it("AccountNotFound maps to its flat key (account_id payload not surfaced)", () => {
    expect(assetMutationErrorToI18n({ code: "AccountNotFound", account_id: "acc-1" })).toEqual({
      key: "error.AccountNotFound",
    });
  });

  it.each([
    "Archived",
    "CashAssetNotEditable",
    "DatabaseError",
    "NameAlreadyExists",
    "ActiveHoldings",
  ] as const)("%s unit variant maps to its flat error key", (code) => {
    expect(assetMutationErrorToI18n({ code })).toEqual({ key: `error.${code}` });
  });

  it("an unreachable BC-wide code falls back to error.Unknown", () => {
    expect(
      assetMutationErrorToI18n({ code: "Oversell", available: "0.000001", requested: "0.000002" }),
    ).toEqual({
      key: "error.Unknown",
    });
  });
});

describe("kinds and listings", () => {
  // AST-040 — every kind has a name, a line saying what it means, and a label for its
  // reference and its currency.
  it("gives every kind its own keys", () => {
    const kinds: AssetKind[] = ["Listed", "Crypto", "Custom", "Cash"];
    expect(new Set(kinds.map(assetKindLabelKey)).size).toBe(4);
    expect(new Set(kinds.map(assetKindSaysKey)).size).toBe(4);
    expect(referenceLabelKey("Listed")).toBe("asset.form_reference_label_listed");
    expect(referenceLabelKey("Crypto")).toBe("asset.form_reference_label_crypto");
    expect(referenceLabelKey("Custom")).toBe("asset.form_reference_label");
    expect(referenceLabelKey("Cash")).toBe("asset.form_reference_label");
    expect(currencyLabelKey("Crypto")).toBe("asset.form_currency_label_crypto");
    expect(currencyLabelKey("Listed")).toBe("asset.form_currency_label");
  });

  // window.md § assets-list — one other listing shows in full; several show the first and an ellipsis,
  // the whole list being the hint; none shows nothing.
  it("presents the other listings of an instrument", () => {
    const nasdaq = {
      asset_id: "n",
      reference: "ASML",
      exchange: { code: "XNAS", label: "Nasdaq" },
      currency: "USD",
    };
    const otc = { asset_id: "o", reference: "ASMLF", exchange: null, currency: "USD" };

    expect(presentOtherListings([])).toBeNull();
    expect(presentOtherListings([nasdaq])).toEqual({
      shown: "ASML · Nasdaq · USD",
      hint: "ASML · Nasdaq · USD",
    });
    expect(presentOtherListings([nasdaq, otc])).toEqual({
      shown: "ASML · Nasdaq · USD, …",
      hint: "ASML · Nasdaq · USD\nASMLF · USD",
    });
  });
});

describe("assetRefusalToI18n", () => {
  const REASONS: [AssetInvalidReason, keyof AssetFields][] = [
    [{ code: "NameEmpty" }, "name"],
    [{ code: "ReferenceEmpty" }, "reference"],
    [{ code: "ClassNotAllowed", kind: "Listed", class: "DigitalAsset" }, "class"],
    [{ code: "InvalidCurrency", currency: "ZZZ" }, "currency"],
    [{ code: "InvalidRiskLevel", received: 9 }, "risk_level"],
    [{ code: "IsinRequired" }, "isin"],
    [{ code: "IsinNotAllowed", kind: "Custom" }, "isin"],
    [{ code: "InvalidIsinFormat" }, "isin"],
    [{ code: "ExchangeNotAllowed", kind: "Crypto" }, "exchange"],
    [{ code: "InvalidExchange", exchange_code: "BAR" }, "exchange"],
    [{ code: "InterestNotAllowed", kind: "Crypto" }, "interest_bearing"],
  ];

  it.each(REASONS)(
    "ast_043 says $code under its field, in the three languages",
    (reason, field) => {
      const { fields, error } = assetRefusalToI18n(
        { code: "AssetInvalid", reasons: [reason] },
        "Listed",
      );
      expect(error).toBeNull();
      expect(Object.keys(fields)).toEqual([field]);
      const path = fields[field]?.key.split(".") ?? [];
      for (const locale of [en, fr, de]) {
        const said = path.reduce<unknown>(
          (at, part) => (at as Record<string, unknown>)[part],
          locale,
        );
        expect(said).toEqual(expect.any(String));
      }
    },
  );

  it("ast_043 asks for an empty currency, as for any other field", () => {
    const reasons: AssetInvalidReason[] = [{ code: "InvalidCurrency", currency: "" }];
    expect(assetRefusalToI18n({ code: "AssetInvalid", reasons }, "Listed").fields).toEqual({
      currency: { key: "asset.field_error.CurrencyEmpty" },
    });
    for (const locale of [en, fr, de])
      expect(locale.asset.field_error.CurrencyEmpty).toEqual(expect.any(String));
  });

  it("ast_043 tells every field to correct at once", () => {
    const reasons: AssetInvalidReason[] = [
      { code: "ReferenceEmpty" },
      { code: "IsinRequired" },
      { code: "InvalidCurrency", currency: "ZZZ" },
    ];
    expect(assetRefusalToI18n({ code: "AssetInvalid", reasons }, "Listed").fields).toEqual({
      reference: { key: "asset.field_error.ReferenceEmpty.Listed" },
      isin: { key: "asset.field_error.IsinRequired" },
      currency: { key: "asset.field_error.InvalidCurrency", vars: { currency: "ZZZ" } },
    });
  });

  // AST-042 — why the currency cannot change is said under it, in every language.
  it("ast_042 says under the currency, in the three languages, that it stays", () => {
    expect(assetRefusalToI18n({ code: "CurrencyNotEditable" }, "Listed")).toEqual({
      fields: { currency: { key: "asset.edit_error_currency_kept" } },
      error: null,
    });
    for (const locale of [en, fr, de]) {
      expect(locale.asset.edit_error_currency_kept).toEqual(expect.any(String));
    }
  });

  it("keeps a refusal about no field apart", () => {
    expect(assetRefusalToI18n({ code: "Archived" }, "Listed")).toEqual({
      fields: {},
      error: { key: "error.Archived" },
    });
  });
});

describe("fieldErrorsToShow", () => {
  it("ast_014 drops a field's message once what it holds is not what was sent", () => {
    const sent: AssetFields = {
      name: "",
      reference: "",
      isin: "",
      class: "Stocks",
      currency: "EUR",
      risk_level: 3,
      exchange: null,
      interest_bearing: false,
    };
    const errors = { name: { key: "name" }, reference: { key: "reference" } };
    expect(fieldErrorsToShow(errors, sent, sent)).toEqual(errors);
    expect(fieldErrorsToShow(errors, sent, { ...sent, reference: "ARD" })).toEqual({
      name: { key: "name" },
    });
  });
});

describe("presentHeld", () => {
  const t = (_key: string, vars: { account: string; quantity: string }) =>
    `${vars.account}: ${vars.quantity}`;

  // AST-045 — the accounts as the core orders them, one a line.
  it("names each account with its quantity", () => {
    const held_in = [
      { account_name: "Bank", quantity: "6" },
      { account_name: "PEA", quantity: "20" },
    ];
    expect(presentHeld({ quantity: "26", held_in }, t)).toEqual({
      shown: "26",
      hint: "Bank: 6\nPEA: 20",
    });
  });

  // NUM-014 — a quantity cut gives its exact value first.
  it("gives the exact quantity first where it is cut", () => {
    const held_in = [{ account_name: "Wallet", quantity: "0.01234567" }];
    const { shown, hint } = presentHeld({ quantity: "0.01234567", held_in }, t);
    expect(shown).toMatch(/^0[.,]0123…$/);
    expect(hint).toMatch(/^0[.,]01234567\nWallet: 0[.,]01234567$/);
  });

  it("shows a dash when no account holds it", () => {
    expect(presentHeld({ quantity: null, held_in: [] }, t)).toEqual({ shown: "—", hint: null });
  });
});
