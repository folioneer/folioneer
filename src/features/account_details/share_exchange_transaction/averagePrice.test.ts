import { describe, expect, it } from "vitest";
import type { ShareExchangeView } from "@/bindings";
import { shareExchangeAveragePriceMicro } from "./averagePrice";

const exchange = { cost_given: 5_000_000_000, quantity_given: "100" } as ShareExchangeView;

describe("shareExchangeAveragePriceMicro", () => {
  // SHX-030 — the correction's average price: the cost given up over the quantity given up.
  it("gives an exchange's average price as its form shows it", () => {
    expect(shareExchangeAveragePriceMicro(exchange)).toBe(50_000_000);
  });
});
