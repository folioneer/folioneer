import { describe, expect, it } from "vitest";
import { microToFormatted } from "@/lib/microUnits";
import { shareExchangeErrorToI18n } from "./takeOutErrors";

// #521 (window.md § share-exchange-form) — the exchange form's refusals.
describe("shareExchangeErrorToI18n", () => {
  it("maps a refusal for lack of units under the quantity, the others below the form", () => {
    expect(
      shareExchangeErrorToI18n({ code: "QuantityNotPositive" }, "ALP", "2026-06-15", "en"),
    ).toEqual({ message: { key: "error.QuantityNotPositive" }, onQuantity: true });
    expect(
      shareExchangeErrorToI18n({ code: "ShareExchangeSameAsset" }, "ALP", "2026-06-15", "en"),
    ).toEqual({
      message: { key: "share_exchange.error_ShareExchangeSameAsset" },
      onQuantity: false,
    });
    expect(
      shareExchangeErrorToI18n(
        { code: "ShareExchangeRateMissing", from_currency: "USD", to_currency: "EUR" },
        "ALP",
        "2026-06-15",
        "en",
      ).message,
    ).toEqual({
      key: "share_exchange.error_ShareExchangeRateMissing",
      vars: { from: "USD", to: "EUR" },
    });
    expect(
      shareExchangeErrorToI18n({ code: "DatabaseError" }, "ALP", "2026-06-15", "en").message,
    ).toEqual({ key: "error.DatabaseError" });
  });

  it("shows a shortage under the quantity, and an archived asset or a cash shortfall below", () => {
    expect(
      shareExchangeErrorToI18n(
        { code: "Oversell", available: "100", requested: "120" },
        "ALP",
        "2026-06-15",
        "en",
      ).onQuantity,
    ).toBe(true);
    expect(
      shareExchangeErrorToI18n({ code: "ArchivedAsset" }, "ALP", "2026-06-15", "en").message,
    ).toEqual({ key: "share_exchange.error_ArchivedAsset" });
    expect(
      shareExchangeErrorToI18n(
        { code: "InsufficientCash", current_balance_micros: 10_000_000, currency: "EUR" },
        "ALP",
        "2026-06-15",
        "en",
      ).message,
    ).toEqual({
      key: "cash.insufficient_cash_inline",
      vars: { balance: microToFormatted(10_000_000, 2), currency: "EUR" },
    });
  });

  it("says that a spin-off pays no cash", () => {
    expect(
      shareExchangeErrorToI18n({ code: "SpinOffWithCash" }, "ALP", "2026-06-15", "en").message,
    ).toEqual({ key: "share_exchange.error_SpinOffWithCash" });
  });
});
