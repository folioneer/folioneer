import { afterEach, describe, expect, it } from "vitest";
import type { Transaction } from "@/bindings";
import { setDisplayLocale } from "@/lib/displayLocale";
import {
  deleteConfirmKey,
  rowOperation,
  shareExchangeLineKey,
  toTransactionRow,
  transactionTypeKey,
  transferLineKey,
} from "./presenter";
import {
  transactionDraftErrorToI18n,
  transactionLoadErrorToI18n,
  transactionMutationErrorToI18n,
} from "./transactionErrors";

const MICRO = 1_000_000;

const openingBalanceTx = {
  id: "tx-ob",
  account_id: "account-1",
  asset_id: "asset-1",
  transaction_type: "OpeningBalance" as const,
  date: "2024-01-10",
  quantity: "2",
  unit_price: 50 * MICRO, // stored computed value (TRX-047: total_cost / quantity)
  exchange_rate: 1 * MICRO,
  fees: 0,
  total_amount: 100 * MICRO,
  note: null,
  realized_pnl: null,
  created_at: "2024-01-10T00:00:00Z",
  write_off_reason: null,
  transfer_id: null,
  added_deposit: false,
  split_factor: null,
  dividend_amount: null,
  dividend_currency: null,
  share_exchange_id: null,
  value_received: null,
  spin_off_percentage: null,
  operation_group_id: null,
  received_amount: null,
  received_currency: null,
};

describe("toTransactionRow — OpeningBalance", () => {
  // TRX-052: type field carries "OpeningBalance" so the component can build the i18n key
  it("TRX-052: type is 'OpeningBalance' for i18n key construction", () => {
    const row = toTransactionRow(openingBalanceTx, "Apple", "My Account");
    expect(row.type).toBe("OpeningBalance");
  });

  // TRX-053: unit price column shows the stored computed unit_price (total_cost / quantity)
  it("TRX-053: unitPrice shows stored unit_price value", () => {
    const row = toTransactionRow(openingBalanceTx, "Apple", "My Account");
    expect(row.unitPrice).toBe("50,00");
  });

  // TRX-054: realized P&L is null — no P&L event for opening balance entries
  it("TRX-054: realizedPnl and realizedPnlRaw are null", () => {
    const row = toTransactionRow(openingBalanceTx, "Apple", "My Account");
    expect(row.realizedPnl).toBeNull();
    expect(row.realizedPnlRaw).toBeNull();
  });
});

describe("toTransactionRow — cash transactions (CSH-101)", () => {
  const depositTx = {
    id: "tx-dep",
    account_id: "account-1",
    asset_id: "system-cash-eur",
    transaction_type: "Deposit" as const,
    date: "2025-06-15",
    quantity: "250",
    unit_price: 1 * MICRO,
    exchange_rate: 1 * MICRO,
    fees: 0,
    total_amount: 250 * MICRO,
    note: null,
    realized_pnl: null,
    created_at: "2025-06-15T10:00:00Z",
    write_off_reason: null,
    transfer_id: null,
    added_deposit: false,
    split_factor: null,
    dividend_amount: null,
    dividend_currency: null,
    share_exchange_id: null,
    value_received: null,
    spin_off_percentage: null,
    operation_group_id: null,
    received_amount: null,
    received_currency: null,
  };
  const withdrawalTx = { ...depositTx, transaction_type: "Withdrawal" as const, id: "tx-wd" };

  // CSH-101 / TXL-023 — Deposit type round-trips for the i18n key
  it("Deposit type label is 'Deposit'", () => {
    const row = toTransactionRow(depositTx, "Cash EUR", "My Account");
    expect(row.type).toBe("Deposit");
  });

  // CSH-101 / TXL-023 — Withdrawal type round-trips for the i18n key
  it("Withdrawal type label is 'Withdrawal'", () => {
    const row = toTransactionRow(withdrawalTx, "Cash EUR", "My Account");
    expect(row.type).toBe("Withdrawal");
  });

  // TXL-022 — realized P&L is null on cash transactions; UI renders "—"
  it("Deposit realizedPnl is null", () => {
    const row = toTransactionRow(depositTx, "Cash EUR", "My Account");
    expect(row.realizedPnl).toBeNull();
  });
});

// FSD-022 / FSD-050 — FreeShares transaction type round-trips through toTransactionRow
describe("toTransactionRow — FreeShares (FSD-022/050)", () => {
  const MICRO = 1_000_000;
  const freeSharesTx = {
    id: "tx-fsd-1",
    account_id: "account-1",
    asset_id: "asset-equity-1",
    transaction_type: "FreeShares" as const,
    date: "2026-06-12",
    quantity: "5",
    unit_price: 0,
    exchange_rate: 1 * MICRO,
    fees: 0,
    total_amount: 0,
    note: null,
    realized_pnl: null,
    created_at: "2026-06-12T10:00:00Z",
    write_off_reason: null,
    transfer_id: null,
    added_deposit: false,
    split_factor: null,
    dividend_amount: null,
    dividend_currency: null,
    share_exchange_id: null,
    value_received: null,
    spin_off_percentage: null,
    operation_group_id: null,
    received_amount: null,
    received_currency: null,
  };

  // FSD-050 — type field carries "FreeShares" so the component can build the i18n key
  // (the key "transaction.type.FreeShares" maps to "Free shares" — FSD-050)
  it("FSD-050: type is 'FreeShares' for i18n key construction", () => {
    const row = toTransactionRow(freeSharesTx, "Apple Inc", "My Account");
    expect(row.type).toBe("FreeShares");
  });

  it("FSD-022: quantity reflects the distributed shares", () => {
    const row = toTransactionRow(freeSharesTx, "Apple Inc", "My Account");
    expect(row.quantity).toBe("5");
  });

  // FSD-023 — total_amount is 0 (no money moved)
  it("FSD-023: totalAmount is '0,00' (no money moved)", () => {
    const row = toTransactionRow(freeSharesTx, "Apple Inc", "My Account");
    expect(row.totalAmount).toBe("0,00");
  });

  // FSD-023 — realized P&L is null (no capital event)
  it("FSD-023: realizedPnl and realizedPnlRaw are null", () => {
    const row = toTransactionRow(freeSharesTx, "Apple Inc", "My Account");
    expect(row.realizedPnl).toBeNull();
    expect(row.realizedPnlRaw).toBeNull();
  });
});

// WOF-057 — a write-off row carries its reason and its realized P&L.
describe("toTransactionRow — WriteOff (WOF-057)", () => {
  it("carries the reason and the realized P&L", () => {
    const row = toTransactionRow(
      {
        id: "tx-wof-1",
        account_id: "account-1",
        asset_id: "asset-btc",
        transaction_type: "WriteOff",
        date: "2026-06-12",
        quantity: "0.1",
        unit_price: 0,
        exchange_rate: 1_000_000,
        fees: 0,
        total_amount: 0,
        note: null,
        realized_pnl: -2_000_000_000,
        created_at: "2026-06-12T10:00:00Z",
        write_off_reason: "Lost",
        transfer_id: null,
        added_deposit: false,
        split_factor: null,
        dividend_amount: null,
        dividend_currency: null,
        share_exchange_id: null,
        value_received: null,
        spin_off_percentage: null,
        operation_group_id: null,
        received_amount: null,
        received_currency: null,
      },
      "Bitcoin",
      "Wallet",
    );
    expect(row.writeOffReason).toBe("Lost");
    expect(row.realizedPnlRaw).toBe(-2_000_000_000);
  });

  it("carries no reason for another type", () => {
    const row = toTransactionRow(
      {
        id: "tx-1",
        account_id: "account-1",
        asset_id: "asset-1",
        transaction_type: "Purchase",
        date: "2026-06-12",
        quantity: "1",
        unit_price: 1_000_000,
        exchange_rate: 1_000_000,
        fees: 0,
        total_amount: 1_000_000,
        note: null,
        realized_pnl: null,
        created_at: "2026-06-12T10:00:00Z",
        write_off_reason: null,
        transfer_id: null,
        added_deposit: false,
        split_factor: null,
        dividend_amount: null,
        dividend_currency: null,
        share_exchange_id: null,
        value_received: null,
        spin_off_percentage: null,
        operation_group_id: null,
        received_amount: null,
        received_currency: null,
      },
      "Apple",
      "Wallet",
    );
    expect(row.writeOffReason).toBeNull();
  });
});

// SPL-060 — a split row shows its micro-scaled factor
// as a trimmed "×N" ratio label.
const splitTx = (factorMicros: number) => ({
  id: "tx-spl-1",
  account_id: "account-1",
  asset_id: "asset-equity-1",
  transaction_type: "Split" as const,
  date: "2026-07-01",
  quantity: "0",
  split_factor: factorMicros,
  unit_price: 0,
  exchange_rate: 1_000_000,
  fees: 0,
  total_amount: 0,
  note: null,
  realized_pnl: null,
  created_at: "2026-07-01T10:00:00Z",
  write_off_reason: null,
  transfer_id: null,
  added_deposit: false,
  dividend_amount: null,
  dividend_currency: null,
  share_exchange_id: null,
  value_received: null,
  spin_off_percentage: null,
  operation_group_id: null,
  received_amount: null,
  received_currency: null,
});

describe("toTransactionRow — the decimals of its figures (NUM-014)", () => {
  afterEach(() => {
    setDisplayLocale("fr");
  });
  const purchase = (over: Partial<Transaction>) =>
    toTransactionRow(
      { ...splitTx(0), transaction_type: "Purchase" as const, split_factor: null, ...over },
      "Bitcoin",
      "My Account",
    );

  it.each([
    ["en", "20", "0.125", "0.0123…", "0.01234567"],
    ["fr", "20", "0,125", "0,0123…", "0,01234567"],
  ])(
    "writes a quantity without useless zeros, cut when long (%s)",
    (locale, whole, short, cut, exact) => {
      setDisplayLocale(locale);
      expect(purchase({ quantity: "20" })).toMatchObject({ quantity: whole, exactQuantity: null });
      expect(purchase({ quantity: "0.125" })).toMatchObject({
        quantity: short,
        exactQuantity: null,
      });
      expect(purchase({ quantity: "0.01234567" })).toMatchObject({
        quantity: cut,
        exactQuantity: exact,
      });
    },
  );

  it("num_s5 shows what a coin worth almost nothing costs, at its rate", () => {
    setDisplayLocale("en");
    const row = purchase({
      quantity: "1000000",
      unit_price: 12,
      exchange_rate: 936_600,
      fees: 1_250_000,
      total_amount: 11_239_200,
      realized_pnl: 2_345_678,
    });
    expect(row).toMatchObject({
      quantity: "1,000,000",
      unitPrice: "0.000012",
      exchangeRate: "0.9366",
      fees: "1.25",
      totalAmount: "11.24",
      realizedPnl: "2.35",
    });
  });
});

describe("toTransactionRow — Split (SPL-060)", () => {
  it("SPL-060: a whole factor renders without decimals (20_000_000 → '×20')", () => {
    const row = toTransactionRow(splitTx(20_000_000), "Alphabet Inc", "My Account");
    expect(row.quantity).toBe("×20");
  });

  it("SPL-060: a fractional factor renders trimmed (1_500_000 → '×1,5' fr)", () => {
    const row = toTransactionRow(splitTx(1_500_000), "Alphabet Inc", "My Account");
    expect(row.quantity).toBe("×1,5");
  });

  it("SPL-060: a reverse-split factor renders trimmed (100_000 → '×0,1' fr)", () => {
    const row = toTransactionRow(splitTx(100_000), "Alphabet Inc", "My Account");
    expect(row.quantity).toBe("×0,1");
  });

  it("SPL-060: type is 'Split' for i18n key construction", () => {
    const row = toTransactionRow(splitTx(2_000_000), "Alphabet Inc", "My Account");
    expect(row.type).toBe("Split");
  });
});

describe("toTransactionRow — Dividend (DIV-023)", () => {
  // DIV-023 — a dividend row shows its amount, as when the amount was its quantity.
  it("DIV-023: a dividend shows its amount in the quantity column", () => {
    const dividend = {
      ...splitTx(0),
      transaction_type: "Dividend" as const,
      split_factor: null,
      dividend_amount: 2_500_000,
      dividend_currency: "USD",
      share_exchange_id: null,
      value_received: null,
      spin_off_percentage: null,
      operation_group_id: null,
      received_amount: null,
      received_currency: null,
    };
    expect(toTransactionRow(dividend, "Asset", "Account").quantity).toBe("2,50");
  });

  // DIV-050 (#734) — a dividend row is typed "Dividend" and has no realized result: the
  // column shows its neutral placeholder.
  it("DIV-050: a dividend row is typed Dividend, with no realized result", () => {
    const dividend = {
      ...splitTx(0),
      transaction_type: "Dividend" as const,
      split_factor: null,
      dividend_amount: 2_500_000,
      dividend_currency: "USD",
      share_exchange_id: null,
      value_received: null,
      spin_off_percentage: null,
      operation_group_id: null,
      received_amount: null,
      received_currency: null,
      realized_pnl: null,
    };
    const row = toTransactionRow(dividend, "Asset", "Account");
    expect(row.type).toBe("Dividend");
    expect(row.realizedPnl).toBeNull();
  });
});

describe("toTransactionRow — a return of capital (#848's mock)", () => {
  const returnOfCapital = (beyondCost: number) => ({
    ...splitTx(0),
    transaction_type: "ReturnOfCapital" as const,
    split_factor: null,
    quantity: "500.123456",
    unit_price: 0,
    total_amount: 460_000_000,
    received_amount: 500_123_456,
    received_currency: "USD",
    realized_pnl: beyondCost,
  });

  it("reads as a dividend's row: the amount received in the quantity column", () => {
    const row = toTransactionRow(returnOfCapital(0), "Borealis", "Broker");
    // Money, at two decimals: a quantity of an asset would show its own.
    expect(row.quantity).toBe("500,12");
    expect(row.totalAmount).toBe("460,00");
    expect(transactionTypeKey(row)).toBe("transaction.type_returnofcapital");
  });

  it("shows what went beyond cost as its realized result", () => {
    const row = toTransactionRow(returnOfCapital(120_000_000), "Borealis", "Broker");
    expect(row.realizedPnl).toBe("120,00");
    expect(row.realizedPnlRaw).toBe(120_000_000);
  });
});

// F27 layer-3 presenter — exhaustive variant coverage across AccountError
// and OpenHoldingError. Payload-bearing variants get pre-formatted micros (presenter
// owns the data formatting; component owns t()).
describe("transactionMutationErrorToI18n", () => {
  it("InsufficientCash interpolates balance (formatted to 2 decimals) and currency", () => {
    expect(
      transactionMutationErrorToI18n({
        code: "InsufficientCash",
        current_balance_micros: 50_000_000,
        currency: "EUR",
      }),
    ).toEqual({
      key: "cash.insufficient_cash_inline",
      vars: { balance: "50,00", currency: "EUR" },
    });
  });

  it("Oversell interpolates available + requested (every decimal they have)", () => {
    expect(
      transactionMutationErrorToI18n({
        code: "Oversell",
        available: "1.5",
        requested: "2",
      }),
    ).toEqual({
      key: "error.Oversell",
      vars: { available: "1,5", requested: "2" },
    });
  });

  it.each([
    "ClosedPosition",
    "CascadingOversell",
    "DividendBeforeHolding",
    "FreeSharesNotHeld",
    "ReturnOfCapitalBeforeHolding",
    "TransactionNotFound",
    "AccountNotFound",
    "NameAlreadyExists",
    "DatabaseError",
    "InvalidDate",
    "DateInFuture",
    "DateTooOld",
    "QuantityNotPositive",
    "AmountNotPositive",
    "UnitPriceNegative",
    "UnitPriceOutOfRange",
    "QuantityOutOfRange",
    "AmountOutOfRange",
    "FeesNegative",
    "ExchangeRateNotPositive",
    "TotalAmountNotPositive",
    "TotalAmountBelowFees",
    "AssetNotFound",
    "ArchivedAsset",
    "OpeningBalanceOnCashAsset",
    "TradeOnCashAsset",
    "ArchivedAssetSell",
    "InvalidTotalCost",
  ] as const)("%s unit variant maps to its flat error key", (code) => {
    // `AccountNotFound` carries `account_id` payload; we strip it because the
    // presenter falls through to the flat key regardless. Other codes are unit.
    const err =
      code === "AccountNotFound"
        ? { code, account_id: "acc-1" }
        : ({ code } as Parameters<typeof transactionMutationErrorToI18n>[0]);
    expect(transactionMutationErrorToI18n(err)).toEqual({ key: `error.${code}` });
  });

  it.each(["NameEmpty", "InvalidCurrency", "NegativeQuantity", "NegativeAveragePrice"] as const)(
    "unreachable account-only code %s falls back to error.Unknown",
    (code) => {
      const err = { code } as Parameters<typeof transactionMutationErrorToI18n>[0];
      expect(transactionMutationErrorToI18n(err)).toEqual({ key: "error.Unknown" });
    },
  );
});

describe("transactionDraftErrorToI18n", () => {
  // TRX-062 — a field not filled yet keeps the form's own message
  it("maps a missing account, asset or date to the form's messages", () => {
    expect(transactionDraftErrorToI18n({ code: "AccountMissing" })).toEqual({
      key: "transaction.error_validation_account",
    });
    expect(transactionDraftErrorToI18n({ code: "AssetMissing" })).toEqual({
      key: "transaction.error_validation_asset",
    });
    expect(transactionDraftErrorToI18n({ code: "DateMissing" })).toEqual({
      key: "transaction.error_validation_date",
    });
    expect(transactionDraftErrorToI18n({ code: "TotalCostMissing" })).toEqual({
      key: "transaction.error_validation_total_cost",
    });
  });

  // TRX-014 — a missing rate names its two currencies
  it("maps a missing rate with its currencies", () => {
    expect(
      transactionDraftErrorToI18n({
        code: "ExchangeRateMissing",
        from_currency: "USD",
        to_currency: "EUR",
      }),
    ).toEqual({ key: "error.ExchangeRateMissing", vars: { from: "USD", to: "EUR" } });
  });

  // TRX-062 — a recording rejection keeps the message recording shows
  it("maps a recording rejection like the recording command", () => {
    expect(
      transactionDraftErrorToI18n({ code: "Oversell", available: "1", requested: "2" }),
    ).toEqual(
      transactionMutationErrorToI18n({
        code: "Oversell",
        available: "1",
        requested: "2",
      }),
    );
  });
});

describe("transactionLoadErrorToI18n", () => {
  it("DatabaseError maps to its flat error key", () => {
    expect(transactionLoadErrorToI18n({ code: "DatabaseError" })).toEqual({
      key: "error.DatabaseError",
    });
  });

  it("AccountNotFound maps to its flat error key", () => {
    expect(transactionLoadErrorToI18n({ code: "AccountNotFound", account_id: "acc-1" })).toEqual({
      key: "error.AccountNotFound",
    });
  });

  it("unreachable code falls back to error.Unknown", () => {
    const err = { code: "NameEmpty" } as Parameters<typeof transactionLoadErrorToI18n>[0];
    expect(transactionLoadErrorToI18n(err)).toEqual({ key: "error.Unknown" });
  });
});

describe("toTransactionRow — parts of a transfer (TRF-056, TRF-057)", () => {
  const other = { id: "acc-2", name: "Wallet" };
  const part = (type: "TransferOut" | "TransferIn" | "WriteOff", transferId: string | null) =>
    toTransactionRow(
      { ...openingBalanceTx, transaction_type: type, transfer_id: transferId } as never,
      "Bitcoin",
      "Exchange",
      other,
    );

  it("names the other account on each part, and none on a row out of any transfer", () => {
    expect(transferLineKey(part("TransferOut", "trf-1"))).toBe("transfer.to_account");
    expect(transferLineKey(part("TransferIn", "trf-1"))).toBe("transfer.from_account");
    expect(transferLineKey(part("WriteOff", "trf-1"))).toBe("transfer.part_of_transfer_to");
    expect(part("WriteOff", null).transferAccount).toBeNull();
    expect(transferLineKey(part("WriteOff", null))).toBeNull();
  });

  it("warns that deleting a part removes the whole transfer", () => {
    expect(deleteConfirmKey(part("TransferIn", "trf-1"))).toBe("transfer.delete_confirm_message");
    expect(deleteConfirmKey(part("WriteOff", null))).toBe("transaction.delete_confirm_message");
    expect(deleteConfirmKey(undefined)).toBe("transaction.delete_confirm_message");
  });
});

// #521 (window.md § share-exchange-form) — under each part, the asset on its other side; deleting
// a part warns that the whole exchange goes.
describe("a share exchange's parts in a journal (#521)", () => {
  const other = { id: "asset-2", name: "Beta Group" };
  const part = (type: string, asset: { id: string; name: string } | null = other) => ({
    ...toTransactionRow(
      { ...openingBalanceTx, transaction_type: type } as never,
      "Alpha",
      "Broker",
    ),
    shareExchangeAsset: asset,
  });

  it("names the asset on the other side of each part, and none elsewhere", () => {
    expect(shareExchangeLineKey(part("ShareExchangeGiven"))).toBe("share_exchange.line_given");
    expect(shareExchangeLineKey(part("ShareExchangeCash"))).toBe("share_exchange.line_cash");
    expect(shareExchangeLineKey(part("ShareExchangeReceived"))).toBe(
      "share_exchange.line_received",
    );
    expect(shareExchangeLineKey(part("Purchase", null))).toBeNull();
  });

  // #524 — a spin-off's parts read as a spin-off, type and line.
  it("names a spin-off's parts as such", () => {
    const given = { ...part("ShareExchangeGiven"), shareExchangeSpinOff: true };
    const received = { ...part("ShareExchangeReceived"), shareExchangeSpinOff: true };
    expect(transactionTypeKey(given)).toBe("transaction.type_spinoffgiven");
    expect(transactionTypeKey(received)).toBe("transaction.type_spinoffreceived");
    expect(transactionTypeKey(part("ShareExchangeGiven"))).toBe(
      "transaction.type_shareexchangegiven",
    );
    expect(shareExchangeLineKey(given)).toBe("share_exchange.line_spin_off_given");
    expect(shareExchangeLineKey(received)).toBe("share_exchange.line_spin_off_received");
    expect(deleteConfirmKey(given)).toBe("share_exchange.delete_confirm_spin_off");
  });

  it("warns that deleting a part removes the whole exchange", () => {
    expect(deleteConfirmKey(part("ShareExchangeCash"))).toBe(
      "share_exchange.delete_confirm_message",
    );
    // The other asset not read yet: the part still warns that the whole exchange goes.
    expect(deleteConfirmKey(part("ShareExchangeGiven", null))).toBe(
      "share_exchange.delete_confirm_message",
    );
  });

  it("maps a part corrected or removed alone to the exchange's message", () => {
    expect(transactionMutationErrorToI18n({ code: "PartOfShareExchange" })).toEqual({
      key: "share_exchange.error_PartOfShareExchange",
    });
    expect(transactionMutationErrorToI18n({ code: "ShareExchangeNotFound" })).toEqual({
      key: "share_exchange.error_ShareExchangeNotFound",
    });
  });
});

describe("toTransactionRow — a share exchange's parts", () => {
  const part = (
    type: "ShareExchangeGiven" | "ShareExchangeReceived" | "ShareExchangeCash",
    over: Partial<Transaction> = {},
  ): Transaction => ({
    ...openingBalanceTx,
    id: `tx-${type}`,
    transaction_type: type,
    share_exchange_id: "shx-1",
    ...over,
  });

  // SHX-050 — each part reads as its type; a side carries its cost per unit and its cost, as
  // a transfer's side does; the cash part its cash and realized result.
  it("SHX-050: each part reads as its type with its own figures", () => {
    const received = toTransactionRow(
      part("ShareExchangeReceived", {
        quantity: "4",
        unit_price: 111 * MICRO,
        total_amount: 444 * MICRO,
        value_received: 250 * MICRO,
        spin_off_percentage: null,
        operation_group_id: null,
        received_amount: null,
        received_currency: null,
      }),
      "New Co",
      "Depot",
    );
    expect(received.type).toBe("ShareExchangeReceived");
    expect([received.unitPrice, received.totalAmount]).toEqual([
      toTransactionRow(part("ShareExchangeGiven", { unit_price: 111 * MICRO }), "", "").unitPrice,
      toTransactionRow(part("ShareExchangeGiven", { total_amount: 444 * MICRO }), "", "")
        .totalAmount,
    ]);
    expect(received.realizedPnl).toBeNull();
    const cash = toTransactionRow(
      part("ShareExchangeCash", {
        quantity: "0",
        total_amount: 100 * MICRO,
        realized_pnl: 44 * MICRO,
      }),
      "Old Co",
      "Depot",
    );
    expect(cash.type).toBe("ShareExchangeCash");
    expect(cash.realizedPnlRaw).toBe(44 * MICRO);
    expect(cash.transferAccount).toBeNull();
  });
});

describe("rowOperation (FRA-052)", () => {
  const assets = [{ id: "dlt", name: "Delta Chemicals" }];
  const shared = {
    lines: 2,
    transaction_type: "FreeShares" as const,
    asset_id: "dlt",
    date: "2026-06-15",
    spin_off: false,
  };

  it("names a line's operation by its first line's asset", () => {
    expect(rowOperation("g", shared, assets)).toEqual({
      groupId: "g",
      lines: 2,
      type: "FreeShares",
      assetName: "Delta Chemicals",
      date: "2026-06-15",
      spinOff: false,
    });
    expect(rowOperation("g", { ...shared, asset_id: "gone" }, assets)?.assetName).toBe("gone");
  });

  it("gives none for a line alone", () => {
    expect(rowOperation(null, shared, assets)).toBeNull();
    expect(rowOperation("g", undefined, assets)).toBeNull();
  });
});

describe("transactionMutationErrorToI18n — the Fraction (FRA-030, FRA-041)", () => {
  it.each([
    "FractionNotBelowOneShare",
    "FractionWithFeesOrRate",
    "OperationGroupNotFound",
  ] as const)("says %s with its own message", (code) => {
    expect(transactionMutationErrorToI18n({ code })).toEqual({ key: `error.${code}` });
  });
});
