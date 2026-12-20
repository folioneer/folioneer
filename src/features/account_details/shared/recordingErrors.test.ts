import { describe, expect, it } from "vitest";
import { transactionMutationErrorToI18n } from "@/features/transactions/shared/transactionErrors";
import { formatQuantity } from "@/lib/microUnits";
import { accountImportErrorToI18n } from "../account_import/presenter";
import { splitMarkErrorToI18n } from "../split_transaction/presenter";
import { dividendErrorToI18n, interestErrorToI18n } from "./incomeErrors";
import {
  fractionErrorToI18n,
  freeSharesErrorToI18n,
  holdingNoteErrorToI18n,
  managementFeeErrorToI18n,
  splitErrorToI18n,
  transactionDraftErrorToI18n,
} from "./recordingErrors";
import {
  shareExchangeErrorToI18n,
  transferErrorToI18n,
  writeOffErrorToI18n,
} from "./takeOutErrors";

// ---------------------------------------------------------------------------
// freeSharesErrorToI18n — F27 presenter for the free-shares error surfaces (FSD).
// Create path (FreeSharesError): AccountNotFound, AssetNotFound, AssetNotHeld,
// FreeSharesOnCashAsset, QuantityNotPositive, InvalidDate, DateInFuture,
// DateTooOld, DatabaseError. Edit path (AccountError via
// correct_transaction): e.g. CascadingOversell, TransactionNotFound. Every flat
// { code } maps to error.{code}.
// ---------------------------------------------------------------------------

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

  // SEL-021 — an oversell reports both quantities
  it("maps an oversell with the available and requested quantities", () => {
    expect(
      transactionDraftErrorToI18n({ code: "Oversell", available: "1", requested: "2.5" }),
    ).toEqual({
      key: "error.Oversell",
      vars: { available: expect.stringContaining("1"), requested: expect.stringContaining("2") },
    });
  });

  // TRX-062 — any other rejection keeps the recording's flat key
  it("maps a recording rejection to its flat error key", () => {
    expect(transactionDraftErrorToI18n({ code: "TotalAmountBelowFees" })).toEqual({
      key: "error.TotalAmountBelowFees",
    });
  });
});

describe("freeSharesErrorToI18n", () => {
  it.each([
    "AccountNotFound",
    "AssetNotFound",
    "AssetNotHeld",
    "FreeSharesOnCashAsset",
    "QuantityNotPositive",
    "QuantityOutOfRange",
    "InvalidDate",
    "DateInFuture",
    "DateTooOld",
    "DatabaseError",
  ] as const)("create-path %s maps to its flat error key", (code) => {
    expect(freeSharesErrorToI18n({ code } as never)).toEqual({ key: `error.${code}` });
  });

  it.each(["CascadingOversell", "TransactionNotFound"] as const)(
    "edit-path %s maps to its flat error key",
    (code) => {
      expect(freeSharesErrorToI18n({ code } as never)).toEqual({ key: `error.${code}` });
    },
  );

  it.each(["NegativeQuantity", "NegativeAveragePrice"] as const)(
    "keyless holding-internal code %s falls back to error.Unknown",
    (code) => {
      expect(freeSharesErrorToI18n({ code } as never)).toEqual({ key: "error.Unknown" });
    },
  );
});

describe("managementFeeErrorToI18n (FEE-021/011/027)", () => {
  // FEE-028 — the rejection carries the held quantity; the message shows it formatted.
  it("passes the held quantity of ResultingQuantityNotBelowHeld as a formatted var", () => {
    expect(
      managementFeeErrorToI18n({
        code: "ResultingQuantityNotBelowHeld",
        held_quantity: "25",
      }),
    ).toEqual({ key: "error.ResultingQuantityNotBelowHeld", vars: { held: "25" } });
  });

  it.each([
    "AssetNotFound",
    "AssetNotHeld",
    "ManagementFeeOnCashAsset",
    "PercentageNotPositive",
    "PercentageAboveHundred",
    "CascadingOversell",
    "QuantityNotPositive",
    "QuantityOutOfRange",
    "RateNotPositive",
    "RateAboveHundred",
    "EndBeforeStart",
    "ScheduleAlreadyExists",
    "ScheduleNotFound",
    "DatabaseError",
  ] as const)("%s maps to its flat error key", (code) => {
    expect(managementFeeErrorToI18n({ code } as never)).toEqual({ key: `error.${code}` });
  });
});

describe("holdingNoteErrorToI18n (HNO-011/020/021)", () => {
  it.each([
    "NoteTextEmpty",
    "NoteTextTooLong",
    "ThresholdNotPositive",
    "ThresholdIncomplete",
    "NoteOnCashAsset",
    "NoteOnUnheldAsset",
    "AccountNotFound",
    "AssetNotFound",
    "DatabaseError",
  ] as const)("%s maps to its flat error key", (code) => {
    expect(holdingNoteErrorToI18n({ code } as never)).toEqual({ key: `error.${code}` });
  });

  it.each(["NegativeQuantity", "NegativeAveragePrice"] as const)(
    "keyless holding-internal code %s falls back to error.Unknown",
    (code) => {
      expect(holdingNoteErrorToI18n({ code } as never)).toEqual({ key: "error.Unknown" });
    },
  );
});

// WOF-055 / #607 — a refusal for lack of units under the quantity, naming what was held on
// the date; the rest below the form.
describe("writeOffErrorToI18n", () => {
  const refuse = (err: unknown) => writeOffErrorToI18n(err as never, "BTC", "2026-10-21", "fr");

  it("names what was held on the date for an oversell", () => {
    expect(refuse({ code: "Oversell", available: "0.2", requested: "0.3" })).toEqual({
      message: {
        key: "transaction.error_over_held_on",
        vars: { held: "0,2", reference: "BTC", date: "21/10/2026" },
      },
      onQuantity: true,
    });
  });

  it("names the date for a position not held then", () => {
    expect(refuse({ code: "ClosedPosition" })).toEqual({
      message: {
        key: "transaction.error_none_held_on",
        vars: { reference: "BTC", date: "21/10/2026" },
      },
      onQuantity: true,
    });
  });

  it.each([
    ["CascadingOversell", "transaction.error_later_left_short"],
    ["QuantityNotPositive", "error.QuantityNotPositive"],
    ["QuantityOutOfRange", "error.QuantityOutOfRange"],
  ] as const)("%s shows under the quantity", (code, key) => {
    expect(refuse({ code })).toEqual({ message: { key }, onQuantity: true });
  });

  it.each([
    ["ArchivedAsset", "write_off.error_archived"],
    ["NegativeQuantity", "error.Unknown"],
    ["DateInFuture", "error.DateInFuture"],
    ["AssetNotFound", "error.AssetNotFound"],
  ] as const)("%s shows below the form", (code, key) => {
    expect(refuse({ code })).toEqual({ message: { key }, onQuantity: false });
  });
});

// FRA-011 / FRA-013A — a Fraction recorded alone refused: both quantities of an oversell,
// else the refusal's own sentence.
describe("fractionErrorToI18n", () => {
  it("says both quantities of an oversell and names any other refusal", () => {
    expect(fractionErrorToI18n({ code: "Oversell", available: "0.25", requested: "0.5" })).toEqual({
      key: "error.Oversell",
      vars: { available: formatQuantity("0.25", 6), requested: formatQuantity("0.5", 6) },
    });
    expect(fractionErrorToI18n({ code: "FractionOperationOfAnotherAsset" })).toEqual({
      key: "error.FractionOperationOfAnotherAsset",
    });
  });
});

// ACC-061 — every form names the archived account that refuses the recording.
describe("an archived account (ACC-061, ACC-061A)", () => {
  const refused = {
    code: "ArchivedAccount",
    account_id: "a",
    account_name: "Old Broker",
    transfer_end: "Receiving",
  } as const;
  const told = { key: "error.ArchivedAccountReceiving", vars: { account: "Old Broker" } };

  it.each([
    ["free shares", freeSharesErrorToI18n],
    ["split", splitErrorToI18n],
    ["management fee", managementFeeErrorToI18n],
    ["holding note", holdingNoteErrorToI18n],
    ["dividend", dividendErrorToI18n],
    ["interest", interestErrorToI18n],
    ["split mark", splitMarkErrorToI18n],
    ["transaction", transactionMutationErrorToI18n],
    ["import", accountImportErrorToI18n],
  ] as const)("%s", (_form, toMessage) => {
    expect(toMessage(refused)).toEqual(told);
  });

  it.each([
    ["transfer", transferErrorToI18n],
    ["write-off", writeOffErrorToI18n],
    ["share exchange", shareExchangeErrorToI18n],
  ] as const)("%s, not under the quantity", (_form, toMessage) => {
    expect(toMessage(refused, "ALP", "2026-06-15", "en")).toEqual({
      message: told,
      onQuantity: false,
    });
  });
});
