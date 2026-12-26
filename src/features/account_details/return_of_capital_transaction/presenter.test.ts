import { describe, expect, it } from "vitest";
import type { ReturnOfCapitalError, Transaction } from "@/bindings";
import { microToFormatted } from "@/lib/microUnits";
import { returnOfCapitalErrorToI18n, toEditedReturnOfCapital } from "./presenter";

const recorded = (fields: Partial<Transaction>): Transaction =>
  ({
    id: "tx-roc-1",
    account_id: "acc-1",
    asset_id: "asset-1",
    transaction_type: "ReturnOfCapital",
    date: "2026-05-12",
    quantity: "45",
    exchange_rate: 920_000,
    note: "0.15 USD a share",
    received_amount: 45_000_000,
    received_currency: "USD",
    ...fields,
  }) as Transaction;

describe("returnOfCapitalErrorToI18n (#554's mock)", () => {
  // ROC-S6 — the refusal the form says under its fields.
  it("says an asset never held on that date in the form's own words", () => {
    expect(returnOfCapitalErrorToI18n({ code: "ReturnOfCapitalBeforeHolding" })).toEqual({
      key: "return_of_capital.error_not_held_on_date",
    });
  });

  it.each([
    "AmountNotPositive",
    "ExchangeRateNotPositive",
    "ExchangeRateNotOne",
    "DateInFuture",
    "TransactionNotFound",
  ] as const)("says %s with the core's sentence", (code) => {
    expect(returnOfCapitalErrorToI18n({ code } as ReturnOfCapitalError)).toEqual({
      key: `error.${code}`,
    });
  });

  // ROC-S9 — the cash there is, when the correction would leave a debit short of it.
  it("says the cash available when it is short", () => {
    const short = {
      code: "InsufficientCash",
      current_balance_micros: 12_500_000,
      currency: "EUR",
    } as ReturnOfCapitalError;
    expect(returnOfCapitalErrorToI18n(short)).toEqual({
      key: "cash.insufficient_cash_inline",
      vars: { balance: microToFormatted(12_500_000, 2), currency: "EUR" },
    });
  });

  it("falls back to the generic sentence for a code the form cannot meet", () => {
    expect(returnOfCapitalErrorToI18n({ code: "ReturnOfCapitalOnCashAsset" })).toEqual({
      key: "error.Unknown",
    });
  });

  // ROC-010 — the two currencies the total can be in are named, and the rate it lacks.
  it("names the currencies of a total whose currency or rate is refused", () => {
    const currencies = { asset_currency: "USD", account_currency: "EUR" };
    for (const code of ["PaymentCurrencyMissing", "PaymentCurrencyNeither"] as const) {
      expect(returnOfCapitalErrorToI18n({ code, ...currencies })).toEqual({
        key: `error.${code}`,
        vars: { asset: "USD", account: "EUR" },
      });
    }
    expect(returnOfCapitalErrorToI18n({ code: "PaymentTakesNoRate" })).toEqual({
      key: "error.PaymentTakesNoRate",
    });
    expect(
      returnOfCapitalErrorToI18n({
        code: "ExchangeRateMissing",
        from_currency: "USD",
        to_currency: "EUR",
      }),
    ).toEqual({ key: "error.ExchangeRateMissing", vars: { from: "USD", to: "EUR" } });
  });
});

describe("toEditedReturnOfCapital (ROC-030)", () => {
  // The figures exact, to their last decimal: saving without typing changes none.
  it("opens on the total received and the rate as recorded", () => {
    const stored = recorded({ received_amount: 45_123_456, exchange_rate: 921_400 });
    expect(toEditedReturnOfCapital(stored, "USD", "EUR")).toEqual({
      transactionId: "tx-roc-1",
      accountId: "acc-1",
      assetId: "asset-1",
      date: "2026-05-12",
      amount: "45.123456",
      exchangeRate: "0.9214",
      note: "0.15 USD a share",
      amountInAccountCurrency: false,
    });
  });

  // TRX-024 — a round figure is filled with three decimals, as in every form.
  it("opens with at least three decimals on the total and the rate (TRX-024)", () => {
    const stored = recorded({ received_amount: 45_000_000, exchange_rate: 920_000 });
    expect(toEditedReturnOfCapital(stored, "USD", "EUR")).toMatchObject({
      amount: "45.000",
      exchangeRate: "0.920",
    });
  });

  // ROC-010 — a total recorded in the account's currency keeps its mode.
  it("recognises a total received in the account's currency", () => {
    const stored = recorded({ received_currency: "EUR", exchange_rate: 1_000_000 });
    expect(toEditedReturnOfCapital(stored, "USD", "EUR").amountInAccountCurrency).toBe(true);
  });

  // ROC-030 — the asset's currency changed since: the recorded rate is not its rate, and one
  // has to be typed.
  it("opens with no rate when the asset took another currency since", () => {
    const stored = recorded({ received_currency: "USD", exchange_rate: 920_000 });
    const edited = toEditedReturnOfCapital(stored, "CAD", "EUR");
    expect([edited.exchangeRate, edited.amountInAccountCurrency]).toEqual(["", false]);
  });

  // ROC-010 — within one currency there is no rate to show.
  it("opens a same-currency one with no rate", () => {
    const stored = recorded({ received_currency: "EUR", exchange_rate: 1_000_000, note: null });
    const edited = toEditedReturnOfCapital(stored, "EUR", "EUR");
    expect([edited.exchangeRate, edited.amountInAccountCurrency, edited.note]).toEqual([
      "",
      true,
      "",
    ]);
  });
});
