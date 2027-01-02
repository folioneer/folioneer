import { describe, expect, it } from "vitest";
import type { Transaction, TransactionType } from "@/bindings";
import { setDisplayLocale } from "@/lib/displayLocale";
import { deletedFigures } from "./deletedFigures";

const of = (transaction_type: TransactionType, over: Partial<Transaction> = {}) =>
  deletedFigures({
    transaction_type,
    asset_id: "acme",
    transfer_id: null,
    quantity: "10",
    total_amount: 1_500_000_000,
    ...over,
  } as Transaction);

describe("deletedFigures (#1602)", () => {
  it("#1602 gives an amount where the journal shows one, and units to what moves them elsewhere", () => {
    setDisplayLocale("en");
    for (const type of ["Purchase", "Sell", "Deposit", "Dividend"] as const) {
      expect(of(type)).toEqual({ quantity: null, amount: "1,500.00" });
    }
    expect(of("ShareExchangeGiven")).toEqual({ quantity: "10", amount: "1,500.00" });
    const transfer = { transfer_id: "t" };
    expect(of("TransferIn", transfer)).toEqual({ quantity: "10", amount: "1,500.00" });
    expect(of("WriteOff", transfer)).toEqual({ quantity: "10", amount: null });
    for (const type of ["Split", "FreeShares", "WriteOff", "Interest"] as const) {
      expect(of(type)).toEqual({ quantity: null, amount: null });
    }
  });

  it("#1602 gives the cash an interest credits", () => {
    setDisplayLocale("en");
    const cash = { asset_id: "system-cash-eur", total_amount: 0 };
    expect(of("Interest", cash)).toEqual({ quantity: null, amount: "10.00" });
  });

  // A Cash Asset's quantity is its amount.
  it("#1658 gives the amount alone of a cash transfer's side", () => {
    setDisplayLocale("en");
    const cash = { asset_id: "system-cash-eur", transfer_id: "t", quantity: "1500" };
    for (const type of ["TransferIn", "TransferOut"] as const) {
      expect(of(type, cash)).toEqual({ quantity: null, amount: "1,500.00" });
      expect(of(type, { transfer_id: "t" })).toEqual({ quantity: "10", amount: "1,500.00" });
    }
  });
});
