import { describe, expect, it } from "vitest";
import type { Transaction } from "@/bindings";
import { formatQuantity, microToFormattedFactor } from "@/lib/microUnits";
import { fractionOperationLabel } from "./fractionMessages";

// FRA-013A — an operation a Fraction may name reads as what it is, its figure and its date.
describe("fractionOperationLabel", () => {
  const operation = (fields: Partial<Transaction>) =>
    ({
      id: "op-1",
      date: "2026-06-12",
      quantity: "1.5",
      split_factor: null,
      ...fields,
    }) as Transaction;

  it("names a split by its factor", () => {
    expect(
      fractionOperationLabel(
        operation({ transaction_type: "Split", split_factor: 1_500_000 }),
        "en",
      ),
    ).toEqual({
      key: "fraction.operation_split",
      vars: { factor: microToFormattedFactor(1_500_000), date: "6/12/2026" },
    });
  });

  // A split read without `split_factor` carries its factor as its quantity, as the core
  // reads it (`Transaction::factor`) and the journal writes it.
  it("names a split without its factor field by the factor its quantity carries", () => {
    expect(
      fractionOperationLabel(operation({ transaction_type: "Split", quantity: "2" }), "en"),
    ).toEqual({
      key: "fraction.operation_split",
      vars: { factor: microToFormattedFactor(2_000_000), date: "6/12/2026" },
    });
  });

  it("names free shares and a share exchange's received side by their quantity", () => {
    expect(
      fractionOperationLabel(operation({ transaction_type: "FreeShares", quantity: "3" }), "en"),
    ).toEqual({
      key: "fraction.operation_free_shares",
      vars: { quantity: formatQuantity("3"), date: "6/12/2026" },
    });
    expect(
      fractionOperationLabel(
        operation({ transaction_type: "ShareExchangeReceived", quantity: "4.5" }),
        "en",
      ),
    ).toEqual({
      key: "fraction.operation_share_exchange",
      vars: { quantity: formatQuantity("4.5"), date: "6/12/2026" },
    });
  });
});
