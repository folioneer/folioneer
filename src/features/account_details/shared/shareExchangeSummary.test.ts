import { describe, expect, it } from "vitest";
import { microToFormatted } from "@/lib/microUnits";
import { shareExchangeSummary, shareExchangeValueHint } from "./shareExchangeSummary";
import { shareExchangeErrorToI18n } from "./takeOutErrors";

// #521 (window.md § share-exchange-form) — the exchange form's refusals, summary and the line
// under an empty value.
describe("share exchange form messages (#521)", () => {
  const view = {
    share_exchange_id: "preview",
    account_id: "acc-1",
    asset_given_id: "a",
    asset_received_id: "b",
    date: "2026-06-15",
    quantity_given: "121",
    quantity_received: "181",
    cost_given: 5_469_200_000,
    cost_received: 5_248_270_000,
    cash_paid: 240_000_000,
    cash_rate: 1_000_000,
    cash_credited: 240_000_000,
    cash_share: 220_930_000,
    cash_realized: 19_070_000,
    value_received: 31_500_000,
    spin_off_percentage: null,
    fraction: null,
    value_rate: 1_000_000,
    spin_off: false,
    note: null,
  };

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

  // SHX-052 — what moves and what the cash part realizes, from the core's figures.
  it("summarizes the preview, with the cash part's line when there is one", () => {
    const lines = shareExchangeSummary(view, "ALP", "BET", "EUR");
    expect(lines.map((l) => l.key)).toEqual([
      "share_exchange.summary_moved",
      "share_exchange.summary_cash",
    ]);
    expect(lines[1]?.vars).toEqual({
      cash: microToFormatted(240_000_000, 2),
      share: microToFormatted(220_930_000, 2),
      realized: microToFormatted(19_070_000, 2),
      currency: "EUR",
    });
    const plain = shareExchangeSummary(
      {
        ...view,
        cash_paid: null,
        cash_rate: null,
        cash_credited: null,
        cash_share: null,
        cash_realized: null,
      },
      "ALP",
      "BET",
      "EUR",
    );
    expect(plain.map((l) => l.key)).toEqual(["share_exchange.summary_moved_nothing_realized"]);
  });

  // #524 — a spin-off's summary: what is received, at the cost moved; nothing realized.
  it("summarizes a spin-off in one line", () => {
    const lines = shareExchangeSummary(
      {
        ...view,
        spin_off: true,
        quantity_given: "0",
        cash_paid: null,
        cash_rate: null,
        cash_credited: null,
        cash_share: null,
        cash_realized: null,
        spin_off_percentage: 12_500_000,
        fraction: null,
      },
      "ALP",
      "NEW",
      "EUR",
    );
    expect(lines.map((l) => l.key)).toEqual(["share_exchange.summary_spin_off"]);
    expect(lines[0]?.vars).toEqual(
      expect.objectContaining({ givenReference: "ALP", receivedReference: "NEW", currency: "EUR" }),
    );
    expect(
      shareExchangeErrorToI18n({ code: "SpinOffWithCash" }, "ALP", "2026-06-15", "en").message,
    ).toEqual({ key: "share_exchange.error_SpinOffWithCash" });
  });

  // SHX-011A — the price of the date the core took, or none recorded.
  it("says which price an empty value takes", () => {
    expect(shareExchangeValueHint(null, "BET", "2026-06-15", "EUR", "en")).toBeNull();
    expect(shareExchangeValueHint(view, "BET", "2026-06-15", "EUR", "en")?.key).toBe(
      "share_exchange.value_default",
    );
    expect(
      shareExchangeValueHint({ ...view, value_received: null }, "BET", "2026-06-15", "EUR", "en")
        ?.key,
    ).toBe("share_exchange.value_none");
  });
});
