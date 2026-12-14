import { describe, expect, it } from "vitest";
import { holdingModalTarget } from "./holdingModalTarget";

const holding = { assetId: "asset-1", assetName: "Invented Corp" };
const euros = { name: "Euros", currency: "EUR" };

// TRX-023A — a holding's purchase or sale asks for the rate between two currencies.
describe("holdingModalTarget", () => {
  it("names the holding and its account, and asks for no rate within one currency", () => {
    expect(holdingModalTarget(holding, euros, "account-1", { currency: "EUR" })).toEqual({
      accountName: "Euros",
      assetId: "asset-1",
      assetName: "Invented Corp",
      assetCurrency: "EUR",
      showExchangeRate: false,
    });
  });

  it("asks for the rate between two currencies, and while one is not known", () => {
    const asks = (account?: typeof euros, asset?: { currency: string }) =>
      holdingModalTarget(holding, account, "account-1", asset).showExchangeRate;
    expect(asks(euros, { currency: "USD" })).toBe(true);
    expect(asks(euros, undefined)).toBe(true);
    expect(asks(undefined, { currency: "USD" })).toBe(true);
  });
});
