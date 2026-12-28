import { describe, expect, it } from "vitest";
import { microToFormatted } from "@/lib/microUnits";
import { dividendDraftMessage, dividendErrorToI18n, interestErrorToI18n } from "./incomeErrors";

// ---------------------------------------------------------------------------
// dividendErrorToI18n — F27 presenter for record_dividend error surface (DIV)
// Reachable codes: AccountNotFound, DatabaseError (AccountError);
// AssetNotFound, AssetNotHeld, DividendOnCashAsset (DividendTask);
// AmountNotPositive, ExchangeRateNotPositive, DateInFuture, DateTooOld, InvalidDate,
// TotalAmountNotPositive, QuantityOutOfRange, AmountOutOfRange (AccountError). Unknown codes
// fall to error.Unknown.
// ---------------------------------------------------------------------------

// DIV-021 (#465) — a dividend's quantity is its amount: a quantity past the limit is said as
// the amount past a trillion; every other problem keeps its message.
describe("dividendDraftMessage", () => {
  it("says a quantity past the limit as the amount past a trillion", () => {
    expect(
      dividendDraftMessage({ code: "QuantityOutOfRange" }, { key: "error.QuantityOutOfRange" }),
    ).toEqual({ key: "error.AmountOutOfRange" });
  });

  it("keeps every other problem's message", () => {
    const message = { key: "error.TotalAmountNotPositive" };
    expect(dividendDraftMessage({ code: "TotalAmountNotPositive" }, message)).toBe(message);
    expect(dividendDraftMessage(null, null)).toBeNull();
  });
});

describe("dividendErrorToI18n", () => {
  it("AccountNotFound (carries account_id payload) maps to error.AccountNotFound", () => {
    expect(dividendErrorToI18n({ code: "AccountNotFound", account_id: "acc-1" })).toEqual({
      key: "error.AccountNotFound",
    });
  });

  // DIV-011 — a dividend is judged on its date: its refusal says so.
  it("AssetNotHeld maps to the dividend's own key: not held on that date", () => {
    expect(dividendErrorToI18n({ code: "AssetNotHeld" })).toEqual({
      key: "dividend.error_not_held_on_date",
    });
  });

  // DIV-040 — correcting a dividend to a date before its asset was first held.
  it("DividendBeforeHolding maps to its own sentence", () => {
    expect(dividendErrorToI18n({ code: "DividendBeforeHolding" })).toEqual({
      key: "error.DividendBeforeHolding",
    });
  });

  it.each([
    "DatabaseError",
    "AssetNotFound",
    "DividendOnCashAsset",
    "AmountNotPositive",
    "ExchangeRateNotPositive",
    "DateInFuture",
    "DateTooOld",
    "InvalidDate",
  ] as const)("%s maps to its flat error key", (code) => {
    expect(dividendErrorToI18n({ code })).toEqual({ key: `error.${code}` });
  });

  // DIV-022A (#734) — a rate other than one between the same currency is refused with its reason.
  it("ExchangeRateNotOne maps to its flat error key", () => {
    expect(dividendErrorToI18n({ code: "ExchangeRateNotOne" })).toEqual({
      key: "error.ExchangeRateNotOne",
    });
  });

  // DIV-022 (#465) — an amount that converts to nothing in the account's currency.
  it("TotalAmountNotPositive maps to its flat error key", () => {
    expect(dividendErrorToI18n({ code: "TotalAmountNotPositive" })).toEqual({
      key: "error.TotalAmountNotPositive",
    });
  });

  // DIV-021 / TRX-020 (#465) — a dividend's amount past a trillion, recorded or corrected:
  // its quantity is its amount, so both codes say the figure is too large.
  it.each(["QuantityOutOfRange", "AmountOutOfRange"] as const)(
    "%s maps to the figure above a trillion",
    (code) => {
      expect(dividendErrorToI18n({ code })).toEqual({ key: "error.AmountOutOfRange" });
    },
  );

  it("an unrecognised code falls through to error.Unknown", () => {
    // Cast needed because TypeScript narrows to known union members — this
    // exercises the default branch that guards against future wire codes.
    expect(dividendErrorToI18n({ code: "SomeUnknownCode" } as never)).toEqual({
      key: "error.Unknown",
    });
  });
});

// ---------------------------------------------------------------------------
// interestErrorToI18n — F27 presenter for the interest error surfaces (INT).
// Create path (InterestError): AccountNotFound, AssetNotFound, AssetNotHeld,
// InterestNotEligible, InterestAmountInvalid, PercentageNotPositive,
// PercentageAboveHundred, QuantityNotPositive, InvalidDate, DateInFuture,
// DateTooOld, DatabaseError.
// Edit path (AccountError via correct_transaction): e.g. CascadingOversell,
// TransactionNotFound. Every flat { code } maps to error.{code}.
// ---------------------------------------------------------------------------

describe("interestErrorToI18n (INT-021/011/040)", () => {
  it.each([
    "AccountNotFound",
    "AssetNotFound",
    "AssetNotHeld",
    "InterestNotEligible",
    "InterestAmountInvalid",
    "PercentageNotPositive",
    "PercentageAboveHundred",
    "QuantityNotPositive",
    "QuantityOutOfRange",
    "InvalidDate",
    "DateInFuture",
    "DateTooOld",
    "DatabaseError",
  ] as const)("create-path %s maps to its flat error key", (code) => {
    expect(interestErrorToI18n({ code } as never)).toEqual({ key: `error.${code}` });
  });

  it.each(["CascadingOversell", "TransactionNotFound"] as const)(
    "edit-path %s maps to its flat error key",
    (code) => {
      expect(interestErrorToI18n({ code } as never)).toEqual({ key: `error.${code}` });
    },
  );

  it.each(["NegativeQuantity", "NegativeAveragePrice"] as const)(
    "keyless holding-internal code %s falls back to error.Unknown",
    (code) => {
      expect(interestErrorToI18n({ code } as never)).toEqual({ key: "error.Unknown" });
    },
  );
});

// CSH-081 (#1209) — a correction that leaves a later debit short of cash says what is available.
describe.each([
  ["a dividend", dividendErrorToI18n],
  ["an interest", interestErrorToI18n],
] as const)("%s refused for lack of cash", (_, toMessage) => {
  it("says the cash on the operation's date or after, with its currency", () => {
    expect(
      toMessage({ code: "InsufficientCash", current_balance_micros: 10_000_000, currency: "EUR" }),
    ).toEqual({
      key: "cash.insufficient_cash_inline",
      vars: { balance: microToFormatted(10_000_000, 2), currency: "EUR" },
    });
  });
});
