import { describe, expect, it } from "vitest";
import type { OperationRead, PreviewRow, RowReason } from "@/bindings";
import {
  assetPrefillOf,
  moneyOf,
  rowReasonToI18n,
  rowViewOf,
  rowViewsOf,
} from "./previewPresenter";

const asset = { isin: null, reference: "EX", name: "Exemple" };
const purchase: OperationRead = {
  date: "2025-01-08",
  asset,
  currency: null,
  figures: { type: "Purchase", quantity: 20_000_000, unit_price: 90_000_000, fees: 0 },
};
const row = (status: PreviewRow["status"], amount: number | null = 1): PreviewRow => ({
  line: 3,
  status,
  amount,
});

describe("previewPresenter", () => {
  // IMP-066 — each status shows what the row read.
  it("shows a ready purchase with its figures and funding", () => {
    const view = rowViewOf(
      row({ status: "Ready", operation: purchase, asset_id: "a", funding: 7 }, 1_800),
    );
    expect(view).toMatchObject({
      tone: "ready",
      date: "2025-01-08",
      assetName: "Exemple",
      quantity: 20_000_000,
      amount: 1_800,
      funding: 7,
      operation: { key: "account_import.type_purchase" },
    });
  });

  it("shows a joined trade tax with the line it joins", () => {
    const tax: OperationRead = {
      ...purchase,
      figures: { type: "TradeTax", amount: 5, quantity: null },
    };
    expect(
      rowViewOf(row({ status: "JoinedTradeTax", purchase_line: 2, operation: tax })),
    ).toMatchObject({
      status: { key: "account_import.status_joined", vars: { line: 2 } },
      quantity: null,
      tone: "neutral",
    });
  });

  it("shows a not-imported row with the file's label", () => {
    expect(
      rowViewOf(row({ status: "NotImported", label: "DIVISION", date: "2025-03-20", asset }, null)),
    ).toMatchObject({
      date: "2025-03-20",
      operation: { vars: { label: "DIVISION" } },
      note: { key: "account_import.note_not_imported" },
      amount: null,
    });
  });

  it("keeps what a rejected row read, under its reason", () => {
    const view = rowViewOf(
      row({
        status: "Rejected",
        reason: {
          code: "ManualEntry",
          refusal: { code: "Oversell", available: "0.000001", requested: "0.000002" },
        },
        operation: purchase,
      }),
    );
    expect(view.date).toBe(purchase.date);
    expect(view.tone).toBe("rejected");
    expect(view.note).not.toBeNull();
    expect(view.quantity).not.toBeNull();
  });

  it("shows a rejected row without an operation by its reason alone", () => {
    const view = rowViewOf(
      row(
        {
          status: "Rejected",
          reason: { code: "Unread", rejection: { code: "LineTooShort" } },
          operation: null,
        },
        null,
      ),
    );
    expect(view).toMatchObject({
      tone: "rejected",
      date: null,
      note: { key: "account_import.reason_line_too_short" },
    });
  });

  it("gives an already-recorded row its status", () => {
    expect(
      rowViewOf(
        row({
          status: "AlreadyRecorded",
          operation: purchase,
          asset_id: "a",
          transfer_date: null,
        }),
      ),
    ).toMatchObject({
      status: { key: "account_import.status_already_recorded" },
      transferDate: null,
      note: null,
    });
  });

  // IMP-034, IMP-037 — a tax is in the currency of the purchase it joins.
  it("shows a joined tax in its purchase's currency unless it names its own", () => {
    const currenciesOf = (own: string | null) =>
      rowViewsOf([
        row({ status: "Rejected", reason: { code: "OtherCurrency" }, operation: purchase }),
        {
          ...row({
            status: "JoinedTradeTax",
            purchase_line: 3,
            operation: { ...purchase, currency: own },
          }),
          line: 4,
        },
      ]).map((view) => view.amountCurrency);
    expect(currenciesOf(null)).toEqual(["", ""]);
    expect(currenciesOf("USD")).toEqual(["", "USD"]);
  });

  // IMP-067 — a row reading no asset opens no step.
  it("opens an unknown asset's step only for a row that read one", () => {
    const of = (read: typeof asset) =>
      rowViewOf(row({ status: "UnknownAsset", asset: read, operation: purchase })).opensAsset;
    expect(of(asset)).toBe(true);
    expect(of({ isin: null, reference: null, name: null } as never)).toBe(false);
  });

  // IMP-052 — what the row read and the account's currency.
  it("prefills the asset form", () => {
    expect(assetPrefillOf(asset, "EUR")).toEqual({
      name: "Exemple",
      reference: "EX",
      isin: null,
      currency: "EUR",
      asset_class: null,
      exchange: null,
    });
    expect(assetPrefillOf({ isin: "FR1", reference: null, name: null }, "EUR").name).toBe("");
  });

  it("writes money in the account's currency, or plainly before it is known", () => {
    expect(moneyOf(2_000_000_000, "EUR", "en")).toBe("€2,000.00");
    expect(moneyOf(2_000_000_000, "", "en")).toBe("2,000.00");
    // NUM-014 — two decimals, whatever the currency has.
    expect(moneyOf(1_234_567_000, "JPY", "en")).toBe("¥1,234.57");
    expect(moneyOf(1_234_567, "", "en")).toBe("1.23");
  });

  // A file's currency is free text: one that is no code is written as the file gives it.
  it("writes the currency as given when it is no currency code", () => {
    expect(moneyOf(360_000, "Euro", "en")).toBe("0.36 Euro");
    expect(moneyOf(360_000, "$", "en")).toBe("0.36 $");
    // Pence, not pounds.
    expect(moneyOf(360_000_000, "GBp", "en")).toBe("360.00 GBp");
  });

  // IMP-030, IMP-035, IMP-037 — each reason has its words.
  it.each<[RowReason, string]>([
    [{ code: "OtherCurrency" }, "account_import.reason_other_currency"],
    [{ code: "AssetNotHeld" }, "account_import.reason_not_held"],
    [
      { code: "ManualEntry", refusal: { code: "ClosedPosition" } },
      "account_import.reason_none_held",
    ],
    [
      { code: "ManualEntry", refusal: { code: "CascadingOversell" } },
      "transaction.error_later_left_short",
    ],
    [
      {
        code: "ManualEntry",
        refusal: { code: "InsufficientCash", current_balance_micros: 0, currency: "EUR" },
      },
      "account_import.reason_no_cash",
    ],
    [{ code: "ManualEntry", refusal: { code: "DateInFuture" } }, "error.DateInFuture"],
    [
      { code: "Unread", rejection: { code: "OperationTypeMissing", label: "x" } },
      "account_import.reason_no_type",
    ],
    [
      { code: "Unread", rejection: { code: "DateUnreadable", column: "x" } },
      "account_import.reason_date",
    ],
    [
      { code: "Unread", rejection: { code: "FigureUnreadable", column: "x" } },
      "account_import.reason_figure",
    ],
    [
      { code: "Unread", rejection: { code: "FigureMissing", field: "x" } },
      "account_import.reason_figure_missing",
    ],
    [
      { code: "Unread", rejection: { code: "QuantityZero" } },
      "account_import.reason_quantity_zero",
    ],
    [
      { code: "Unread", rejection: { code: "TradeTaxUnpaired" } },
      "account_import.reason_tax_unpaired",
    ],
  ])("words %j", (reason, key) => {
    expect(rowReasonToI18n(reason).key).toBe(key);
  });

  // IMP-030 — the rejection names the column that does not read.
  it.each(["DateUnreadable", "FigureUnreadable"] as const)("names the column of %s", (code) => {
    const reason: RowReason = { code: "Unread", rejection: { code, column: "Qty" } };
    expect(rowReasonToI18n(reason).vars).toEqual({ column: "Qty" });
  });

  // IMP-035, TRX-020 — a row past the limit speaks of the row, not of a field.
  it.each(["AmountOutOfRange", "UnitPriceOutOfRange", "QuantityOutOfRange"] as const)(
    "words %s for a row",
    (code) => {
      expect(rowReasonToI18n({ code: "ManualEntry", refusal: { code } })).toEqual({
        key: "account_import.reason_past_limit",
      });
    },
  );

  // IMP-035, ACC-061B — the archived account whose cost the row would change.
  it("names the archived account a row would change the cost in", () => {
    expect(
      rowReasonToI18n({
        code: "ManualEntry",
        refusal: {
          code: "ArchivedAccount",
          account_id: "old",
          account_name: "Old Broker",
          transfer_end: "Receiving",
        },
      }),
    ).toEqual({
      key: "account_import.reason_archived_cost",
      vars: { account: "Old Broker" },
    });
  });

  it("says how many are held when a sale goes over them", () => {
    expect(
      rowReasonToI18n({
        code: "ManualEntry",
        refusal: { code: "Oversell", available: "0.01234567", requested: "15" },
      }),
    ).toEqual({
      key: "account_import.reason_over_held",
      vars: { held: expect.stringMatching(/^0[.,]01234567$/) },
    });
  });
});
