import { describe, expect, it } from "vitest";
import type { ShareExchangeView } from "@/bindings";
import { shareExchangeAveragePriceMicro } from "./averagePrice";

const exchange = {
  cost_given: 5_000_000_000,
  quantity_given: "100",
  spin_off: false,
} as ShareExchangeView;

describe("shareExchangeAveragePriceMicro", () => {
  // SHX-030 — the correction's average price: the cost given up over the quantity given up.
  it("gives an exchange's average price as its form shows it", () => {
    expect(shareExchangeAveragePriceMicro(exchange)).toBe(50_000_000);
  });

  // SHX-030A, #1410 — a spin-off gives up no share: there is no average price to show.
  it("gives a spin-off none", () => {
    const spinOff = { ...exchange, quantity_given: "0", spin_off: true };
    expect(shareExchangeAveragePriceMicro(spinOff)).toBeNull();
  });
});
