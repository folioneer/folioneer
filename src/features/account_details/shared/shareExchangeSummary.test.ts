import { describe, expect, it } from "vitest";
import { formatAmount, formatQuantity } from "@/lib/shownFigures";
import { shareExchangeSummary, shareExchangeValueHint } from "./shareExchangeSummary";

// #521 (window.md § share-exchange-form) — the exchange form's summary and the line under an
// empty value.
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

  // SHX-052 — what moves and what the cash part realizes, from the core's figures.
  it("summarizes the preview, with the cash part's line when there is one", () => {
    const lines = shareExchangeSummary(view, "ALP", "BET", "EUR", formatQuantity);
    expect(lines.map((l) => l.key)).toEqual([
      "share_exchange.summary_moved",
      "share_exchange.summary_cash",
    ]);
    expect(lines[1]?.vars).toEqual({
      cash: formatAmount(240_000_000),
      share: formatAmount(220_930_000),
      realized: formatAmount(19_070_000),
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
      formatQuantity,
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
      formatQuantity,
    );
    expect(lines.map((l) => l.key)).toEqual(["share_exchange.summary_spin_off"]);
    expect(lines[0]?.vars).toEqual(
      expect.objectContaining({ givenReference: "ALP", receivedReference: "NEW", currency: "EUR" }),
    );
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
