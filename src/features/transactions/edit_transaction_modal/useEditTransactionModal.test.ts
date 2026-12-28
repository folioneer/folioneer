import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Transaction, TransactionDraft } from "@/bindings";
import { logger } from "@/lib/logger";
import { useEditTransactionModal } from "./useEditTransactionModal";

const { mockCorrectTransaction, mockRecordAssetPrice, mockValidateDraft, mockValidateOpening } =
  vi.hoisted(() => ({
    mockCorrectTransaction: vi.fn(),
    mockRecordAssetPrice: vi.fn(),
    mockValidateDraft: vi.fn(),
    mockValidateOpening: vi.fn(),
  }));

vi.mock("../useTransactions", () => ({
  useTransactions: () => ({
    buyHolding: vi.fn(),
    sellHolding: vi.fn(),
    correctTransaction: mockCorrectTransaction,
    cancelTransaction: vi.fn(),
    getTransactions: vi.fn(),
  }),
}));

vi.mock("../gateway", () => ({
  transactionGateway: {
    recordAssetPrice: mockRecordAssetPrice,
    validateTransactionDraft: mockValidateDraft,
    validateOpeningBalanceDraft: mockValidateOpening,
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: "fr" },
  }),
}));

const MICRO = 1_000_000;

// The draft check (TRX-062) is the backend's: this stand-in reports a missing account, asset
// or date, echoes a typed unit price, and otherwise returns fixed figures.
const fakeDraftCheck = async (draft: TransactionDraft) => {
  if (!draft.account_id) return { status: "error", error: { code: "AccountMissing" } };
  if (!draft.asset_id) return { status: "error", error: { code: "AssetMissing" } };
  if (!draft.date) return { status: "error", error: { code: "DateMissing" } };
  const unit_price = draft.entered.mode === "UnitPrice" ? draft.entered.unit_price : 7_000_000;
  return { status: "ok", data: { unit_price, total_amount: 42_000_000 } };
};

// The check's answer by entry mode: a typed total, or the unit price.
const answersByMode =
  (byPrice: [number, number], byTotal: [number, number]) => async (draft: TransactionDraft) => {
    const [unit_price, total_amount] = draft.entered.mode === "Total" ? byTotal : byPrice;
    return { status: "ok", data: { unit_price, total_amount } };
  };

// 2 units @ 50.0 each, rate=1.0, fees=0 → total=100_000_000
/** The reference the form names in a refusal for lack of units (SEL-046). */
const referenceOf = () => "AAPL";

const baseTransaction: Transaction = {
  id: "tx-existing",
  account_id: "account-1",
  asset_id: "asset-1",
  transaction_type: "Purchase",
  date: "2024-01-10",
  quantity: "2",
  unit_price: 50 * MICRO,
  exchange_rate: 1 * MICRO,
  fees: 0,
  total_amount: 100 * MICRO,
  note: "initial note",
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

// unit_price=0, fees=5 → totalMicro=5*MICRO > 0, passes validation; used for MKT-061
const zeroUnitPriceTransaction: Transaction = {
  ...baseTransaction,
  id: "tx-zero-price",
  unit_price: 0,
  fees: 5 * MICRO,
  total_amount: 5 * MICRO,
};

// TRX-051: 2 units @ total_cost=100, valued at 0.9 → stored unit_price=50 (computed by backend, TRX-047)
const openingBalanceTransaction: Transaction = {
  ...baseTransaction,
  id: "tx-ob",
  transaction_type: "OpeningBalance",
  unit_price: 50 * MICRO,
  exchange_rate: 900_000,
  total_amount: 100 * MICRO,
  fees: 0,
  note: null,
};

describe("useEditTransactionModal", () => {
  beforeEach(() => {
    localStorage.clear();
    mockCorrectTransaction.mockReset();
    mockRecordAssetPrice.mockReset();
    mockValidateOpening.mockReset().mockResolvedValue({ status: "ok", data: { zero_cost: false } });
    mockValidateDraft.mockReset().mockImplementation(fakeDraftCheck);
  });

  // Pre-fill: micro-unit values are converted to decimal strings; the total comes from the check
  it("pre-fills formData from transaction (micro → decimal)", async () => {
    mockValidateDraft.mockImplementation(answersByMode([50 * MICRO, 100 * MICRO], [0, 0]));
    const { result } = renderHook(() =>
      useEditTransactionModal({ referenceOf, transaction: baseTransaction }),
    );
    expect(result.current.formData.quantity).toBe("2.000");
    expect(result.current.formData.unitPrice).toBe("50.000");
    expect(result.current.formData.exchangeRate).toBe("1.000");
    expect(result.current.formData.note).toBe("initial note");
    await waitFor(() => expect(result.current.totalAmountDisplay).toBe("100,000"));
    // TRX-063 — a correction names the transaction it replaces
    expect(mockValidateDraft).toHaveBeenLastCalledWith(
      expect.objectContaining({ kind: "Purchase", correcting: "tx-existing" }),
    );
  });

  // Submit calls correctTransaction with correct args: (id, accountId, dto)
  it("calls correctTransaction with correct args on submit", async () => {
    mockCorrectTransaction.mockResolvedValue({
      data: { id: "tx-existing" },
      error: null,
    });
    const onSubmitSuccess = vi.fn();
    const { result } = renderHook(() =>
      useEditTransactionModal({
        referenceOf,
        transaction: baseTransaction,
        onSubmitSuccess,
      }),
    );
    await waitFor(() => expect(result.current.isFormValid).toBe(true));

    const fakeSubmit = {
      preventDefault: vi.fn(),
    } as unknown as React.FormEvent;

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockCorrectTransaction).toHaveBeenCalledWith(
      "tx-existing",
      "account-1",
      expect.objectContaining({
        quantity: "2",
        unit_price: 50 * MICRO,
        exchange_rate: 1 * MICRO,
      }),
    );
    expect(onSubmitSuccess).toHaveBeenCalledTimes(1);
  });

  // Backend error stays modal open
  it("sets error and does not call onSubmitSuccess on backend error", async () => {
    mockCorrectTransaction.mockResolvedValue({
      data: null,
      error: "Not found",
    });
    const onSubmitSuccess = vi.fn();
    const { result } = renderHook(() =>
      useEditTransactionModal({
        referenceOf,
        transaction: baseTransaction,
        onSubmitSuccess,
      }),
    );
    await waitFor(() => expect(result.current.isFormValid).toBe(true));

    const fakeSubmit = {
      preventDefault: vi.fn(),
    } as unknown as React.FormEvent;
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(result.current.error).toBe("Not found");
    expect(onSubmitSuccess).not.toHaveBeenCalled();
  });

  // SEL-046 — a sale's correction refused for lack of units shows under the
  // quantity, naming what was held then, until the quantity changes; a purchase's
  // refusal stays below the form.
  it.each([
    [
      "Sell",
      { code: "Oversell", available: "1", requested: "2" },
      {
        key: "transaction.error_over_held_on",
        vars: { held: "1", reference: "AAPL", date: "10/01/2024" },
      },
    ],
    [
      "Sell",
      { code: "ClosedPosition" },
      { key: "transaction.error_none_held_on", vars: { reference: "AAPL", date: "10/01/2024" } },
    ],
    ["Sell", { code: "CascadingOversell" }, { key: "transaction.error_later_left_short" }],
    ["Purchase", { code: "CascadingOversell" }, undefined],
  ] as const)("a %s correction refused with %o", async (type, refusal, onQuantity) => {
    mockCorrectTransaction.mockResolvedValue({
      data: null,
      error: { key: `error.${refusal.code}` },
      refusal,
    });
    const transaction = { ...baseTransaction, transaction_type: type } as Transaction;
    const { result } = renderHook(() => useEditTransactionModal({ referenceOf, transaction }));
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });
    expect(result.current.fieldErrors.quantity).toEqual(onQuantity);
    if (onQuantity) {
      expect(result.current.error).toBeNull();
      expect(result.current.isFormValid).toBe(false);
      await act(async () => result.current.handleChange("quantity", "1"));
      expect(result.current.fieldErrors.quantity).toBeUndefined();
    } else {
      expect(result.current.error).toEqual({ key: "error.CascadingOversell" });
    }
  });

  // MKT-052 — recordPrice is always false on edit regardless of localStorage
  it("recordPrice is false on edit mount even when localStorage auto_record_price is true", () => {
    localStorage.setItem("auto_record_price", "true");
    const { result } = renderHook(() =>
      useEditTransactionModal({ referenceOf, transaction: baseTransaction }),
    );
    expect(result.current.recordPrice).toBe(false);
  });

  // MKT-054 — calls recordAssetPrice when recordPrice is manually set to true
  it("calls recordAssetPrice when recordPrice is manually set to true", async () => {
    mockCorrectTransaction.mockResolvedValue({
      data: { id: "tx-existing" },
      error: null,
    });
    mockRecordAssetPrice.mockResolvedValue({ status: "ok", data: null });

    const { result } = renderHook(() =>
      useEditTransactionModal({ referenceOf, transaction: baseTransaction }),
    );

    await act(async () => {
      result.current.setRecordPrice(true);
    });

    const fakeSubmit = {
      preventDefault: vi.fn(),
    } as unknown as React.FormEvent;
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockRecordAssetPrice).toHaveBeenCalledWith("asset-1", "2024-01-10", 50);
  });

  // MKT-062 — a price the core refuses leaves a warning in the log.
  it("warns in the log when the price is refused (MKT-062)", async () => {
    const refusal = { code: "DateInFuture" };
    const warn = vi.spyOn(logger, "warn");
    mockCorrectTransaction.mockResolvedValue({
      data: { id: "tx-existing" },
      error: null,
    });
    mockRecordAssetPrice.mockResolvedValue({ status: "error", error: refusal });

    const props = { referenceOf, transaction: baseTransaction };
    const { result } = renderHook(() => useEditTransactionModal(props));

    await act(async () => {
      result.current.setRecordPrice(true);
    });

    const fakeSubmit = {
      preventDefault: vi.fn(),
    } as unknown as React.FormEvent;
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(warn).toHaveBeenCalledWith("Failed to record asset price after correction", {
      error: refusal,
    });
  });

  // MKT-061 — skip recordAssetPrice when recordPrice is true but unit_price is 0
  it("does not call recordAssetPrice when recordPrice is true but unit_price is 0", async () => {
    mockCorrectTransaction.mockResolvedValue({
      data: { id: "tx-zero-price" },
      error: null,
    });

    const { result } = renderHook(() =>
      useEditTransactionModal({ referenceOf, transaction: zeroUnitPriceTransaction }),
    );

    await act(async () => {
      result.current.setRecordPrice(true);
    });

    const fakeSubmit = {
      preventDefault: vi.fn(),
    } as unknown as React.FormEvent;
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockCorrectTransaction).toHaveBeenCalledWith(
      "tx-zero-price",
      "account-1",
      expect.objectContaining({ unit_price: 0 }),
    );
    expect(mockRecordAssetPrice).not.toHaveBeenCalled();
  });

  // DEBT-073 — a correction opened and saved without typing changes no figure: the form
  // is filled with every decimal recorded, and sends them back as they were.
  it("DEBT-073: a correction saved untouched keeps every recorded decimal", async () => {
    const precise: Transaction = {
      ...baseTransaction,
      id: "tx-precise",
      quantity: "0.123456",
      unit_price: 12_345_678,
      exchange_rate: 921_400,
      fees: 1_500,
    };
    mockValidateDraft.mockImplementation(fakeDraftCheck);
    mockCorrectTransaction.mockResolvedValue({ data: { id: "tx-precise" }, error: null });
    mockRecordAssetPrice.mockResolvedValue({ status: "ok", data: null });
    const { result } = renderHook(() =>
      useEditTransactionModal({ referenceOf, transaction: precise }),
    );
    expect(result.current.formData).toMatchObject({
      quantity: "0.123456",
      unitPrice: "12.345678",
      exchangeRate: "0.9214",
      fees: "0.0015",
    });
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    act(() => result.current.setRecordPrice(true));

    await act(async () => {
      await result.current.handleSubmit({ preventDefault: vi.fn() } as unknown as React.FormEvent);
    });

    expect(mockCorrectTransaction).toHaveBeenCalledWith(
      "tx-precise",
      "account-1",
      expect.objectContaining({
        quantity: "0.123456",
        unit_price: 12_345_678,
        exchange_rate: 921_400,
        fees: 1_500,
      }),
    );
    // MKT-055 — the price recorded with it carries the unit price to its last decimal.
    expect(mockRecordAssetPrice).toHaveBeenCalledWith("asset-1", precise.date, 12.345678);
  });

  // TRX-051: OpeningBalance pre-fill uses total_amount (not unit_price) as the "Total Cost" field
  it("TRX-051: pre-fills unitPrice from total_amount for OpeningBalance", () => {
    const { result } = renderHook(() =>
      useEditTransactionModal({ referenceOf, transaction: openingBalanceTransaction }),
    );
    expect(result.current.formData.unitPrice).toBe("100.000");
  });

  // TRX-051 / DEBT-033: submit sends the typed total cost; the backend derives the unit price
  it("TRX-051: submit sends the typed total cost and rate, zero fees, null note", async () => {
    mockCorrectTransaction.mockResolvedValue({
      data: { id: "tx-ob" },
      error: null,
    });
    const { result } = renderHook(() =>
      useEditTransactionModal({ referenceOf, transaction: openingBalanceTransaction }),
    );

    const fakeSubmit = {
      preventDefault: vi.fn(),
    } as unknown as React.FormEvent;
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockCorrectTransaction).toHaveBeenCalledWith(
      "tx-ob",
      "account-1",
      expect.objectContaining({
        total_amount: 100 * MICRO,
        unit_price: 0,
        exchange_rate: 900_000,
        fees: 0,
        note: null,
      }),
    );
  });

  // CSH-081, CSH-S1 — a purchase corrected without enough cash reads as a new one refused.
  it.each([
    ["Purchase", "transaction.purchase_insufficient_cash"],
    ["Sell", "cash.insufficient_cash_inline"],
  ] as const)("a %s corrected without enough cash is told with %s", async (type, key) => {
    const refusal = {
      code: "InsufficientCash",
      current_balance_micros: 1_000 * MICRO,
      currency: "EUR",
    } as const;
    mockCorrectTransaction.mockResolvedValue({
      data: null,
      error: {
        key: "cash.insufficient_cash_inline",
        vars: { balance: "1 000,00", currency: "EUR" },
      },
      refusal,
    });
    const { result } = renderHook(() =>
      useEditTransactionModal({
        referenceOf,
        transaction: { ...baseTransaction, transaction_type: type },
      }),
    );
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(async () => {
      await result.current.handleSubmit({
        preventDefault: vi.fn(),
      } as unknown as React.FormEvent);
    });
    expect(result.current.error?.key).toBe(key);
  });

  // MKT-062 — recordAssetPrice failure is silent; edit commits and onSubmitSuccess fires
  it("swallows recordAssetPrice rejection and still calls onSubmitSuccess", async () => {
    mockCorrectTransaction.mockResolvedValue({
      data: { id: "tx-existing" },
      error: null,
    });
    mockRecordAssetPrice.mockRejectedValue(new Error("network error"));

    const onSubmitSuccess = vi.fn();
    const { result } = renderHook(() =>
      useEditTransactionModal({
        referenceOf,
        transaction: baseTransaction,
        onSubmitSuccess,
      }),
    );

    await act(async () => {
      result.current.setRecordPrice(true);
    });

    const fakeSubmit = {
      preventDefault: vi.fn(),
    } as unknown as React.FormEvent;
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(result.current.error).toBeNull();
    expect(onSubmitSuccess).toHaveBeenCalledTimes(1);
  });

  // TRX-061 / SEL-051 — total-entry correction.
  describe("total-entry mode", () => {
    const sellTransaction: Transaction = {
      ...baseTransaction,
      id: "tx-sell",
      transaction_type: "Sell",
    };

    const fakeSubmit = { preventDefault: vi.fn() } as unknown as React.FormEvent;

    // TRX-051 — an opening balance's total is its typed total cost, not quantity × cost
    it("shows an opening balance's total cost as typed", () => {
      const { result } = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: openingBalanceTransaction }),
      );
      expect(result.current.totalAmountDisplay).toBe("100,000");
    });

    it("offers total-entry for Purchase and Sell but not OpeningBalance", async () => {
      const purchase = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: baseTransaction }),
      );
      const sell = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: sellTransaction }),
      );
      const ob = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: openingBalanceTransaction }),
      );
      expect(purchase.result.current.isTotalEntryEligible).toBe(true);
      expect(sell.result.current.isTotalEntryEligible).toBe(true);
      expect(ob.result.current.isTotalEntryEligible).toBe(false);
      await waitFor(() => expect(sell.result.current.isFormValid).toBe(true));
      expect(mockValidateDraft).toHaveBeenCalledWith(
        expect.objectContaining({ kind: "Sell", correcting: "tx-sell" }),
      );
      // TRX-066 — an opening balance has its own check, not the trade's
      expect(mockValidateDraft).not.toHaveBeenCalledWith(
        expect.objectContaining({ correcting: "tx-ob" }),
      );
      await waitFor(() => expect(ob.result.current.isFormValid).toBe(true));
    });

    // FRA-030 — a Fraction is corrected as a sale is, by its cash: opened in total mode with
    // the cash credited, which a note-only correction sends back as it was.
    it("corrects a Fraction by its cash, kept as it was", async () => {
      mockCorrectTransaction.mockResolvedValue({ data: { id: "tx-fraction" }, error: null });
      const { result } = renderHook(() =>
        useEditTransactionModal({
          referenceOf,
          transaction: {
            ...baseTransaction,
            id: "tx-fraction",
            transaction_type: "Fraction",
            quantity: "0.3",
            unit_price: 33_333_333,
            total_amount: 10 * MICRO,
          },
        }),
      );
      expect(result.current.isFraction).toBe(true);
      expect(result.current.isTotalMode).toBe(true);
      expect(result.current.totalAmountInput).toBe("10.000");
      await waitFor(() => expect(result.current.isFormValid).toBe(true));
      expect(mockValidateDraft).toHaveBeenCalledWith(
        expect.objectContaining({ kind: "Sell", correcting: "tx-fraction" }),
      );
      act(() => result.current.handleChange("note", "paid by the broker"));
      await act(async () => {
        await result.current.handleSubmit(fakeSubmit);
      });
      expect(mockCorrectTransaction).toHaveBeenCalledWith(
        "tx-fraction",
        "account-1",
        expect.objectContaining({
          total_amount: 10 * MICRO,
          exchange_rate: MICRO,
          fees: 0,
          note: "paid by the broker",
        }),
      );
    });

    // TRX-066 — a corrected opening balance sends what is typed to its draft check: the
    // amount field as its total cost, and none while that field is empty.
    it("TRX-066: a corrected opening balance follows its draft check", async () => {
      const { result } = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: openingBalanceTransaction }),
      );
      await waitFor(() => expect(result.current.isFormValid).toBe(true));
      expect(mockValidateOpening).toHaveBeenLastCalledWith({
        account_id: "account-1",
        asset_id: "asset-1",
        date: openingBalanceTransaction.date,
        quantity: openingBalanceTransaction.quantity,
        total_cost: 100 * MICRO,
        exchange_rate: 900_000,
      });

      mockValidateOpening.mockResolvedValue({
        status: "error",
        error: { code: "TotalCostMissing" },
      });
      act(() => result.current.handleChange("unitPrice", ""));
      await waitFor(() =>
        expect(mockValidateOpening).toHaveBeenLastCalledWith(
          expect.objectContaining({ total_cost: null }),
        ),
      );
      await waitFor(() => expect(result.current.fieldErrors.unitPrice).toBeDefined());
      expect(result.current.problemHint).toBeNull();
      expect(result.current.isFormValid).toBe(false);

      await act(async () => {
        await result.current.handleSubmit(fakeSubmit);
      });
      expect(mockCorrectTransaction).not.toHaveBeenCalled();
    });

    // TRX-S7 / TRX-051 / FXR-043 — a position kept without its rate opens with none, and says
    // what to enter; the rate typed is the one saved.
    it("TRX-S7: a position kept without its rate asks for it", async () => {
      mockValidateOpening.mockImplementation(async (draft) =>
        draft.exchange_rate === null
          ? {
              status: "error",
              error: { code: "ExchangeRateMissing", from_currency: "USD", to_currency: "EUR" },
            }
          : { status: "ok", data: { zero_cost: false } },
      );
      mockCorrectTransaction.mockResolvedValue({ data: { id: "tx-ob" }, error: null });
      const { result } = renderHook(() =>
        useEditTransactionModal({
          referenceOf,
          transaction: { ...openingBalanceTransaction, exchange_rate: 1 * MICRO },
        }),
      );
      expect(result.current.formData.exchangeRate).toBe("");
      await waitFor(() =>
        expect(result.current.problemHint).toEqual({
          key: "transaction.hint_enter_exchange_rate",
        }),
      );
      expect(result.current.isFormValid).toBe(false);

      act(() => result.current.handleChange("exchangeRate", "0.92"));
      await waitFor(() => expect(result.current.isFormValid).toBe(true));
      await act(async () => {
        await result.current.handleSubmit(fakeSubmit);
      });
      expect(mockCorrectTransaction).toHaveBeenCalledWith(
        "tx-ob",
        "account-1",
        expect.objectContaining({ exchange_rate: 920_000, total_amount: 100 * MICRO }),
      );
    });

    // TRX-067 — a problem on a field not typed in yet is a hint, and a check that could
    // not run is said beside the actions: saving is never disabled without a reason.
    it("TRX-067: a corrected opening balance says why it cannot be saved", async () => {
      mockValidateOpening.mockResolvedValue({
        status: "error",
        error: { code: "QuantityNotPositive" },
      });
      const refused = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: openingBalanceTransaction }),
      );
      await waitFor(() =>
        expect(refused.result.current.problemHint).toEqual({
          key: "transaction.hint_enter_quantity",
        }),
      );
      expect(refused.result.current.fieldErrors.quantity).toBeUndefined();
      expect(refused.result.current.isFormValid).toBe(false);
      refused.unmount();

      // TRX-065 — a zero cost warns when an opening balance is created, not when one is
      // corrected: the correction is valid and says nothing.
      mockValidateOpening.mockResolvedValue({ status: "ok", data: { zero_cost: true } });
      const free = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: openingBalanceTransaction }),
      );
      await waitFor(() => expect(free.result.current.isFormValid).toBe(true));
      expect(free.result.current.error).toBeNull();
      free.unmount();

      mockValidateOpening.mockRejectedValue(new Error("ipc down"));
      const failed = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: openingBalanceTransaction }),
      );
      await waitFor(() => expect(failed.result.current.error).toEqual({ key: "error.Unknown" }));
      expect(failed.result.current.isFormValid).toBe(false);
    });

    it("price mode (default) submits total_amount: null", async () => {
      mockCorrectTransaction.mockResolvedValue({ data: { id: "tx-existing" }, error: null });
      const { result } = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: baseTransaction }),
      );
      await waitFor(() => expect(result.current.isFormValid).toBe(true));
      await act(async () => {
        await result.current.handleSubmit(fakeSubmit);
      });
      expect(mockCorrectTransaction).toHaveBeenCalledWith(
        "tx-existing",
        "account-1",
        expect.objectContaining({ total_amount: null }),
      );
    });

    // TRX-061 — the typed purchase total is stored verbatim; unit price is derived.
    it("purchase total mode ships the typed total and a derived unit price", async () => {
      mockValidateDraft.mockImplementation(
        answersByMode([50 * MICRO, 100 * MICRO], [55 * MICRO, 110 * MICRO]),
      );
      mockCorrectTransaction.mockResolvedValue({ data: { id: "tx-existing" }, error: null });
      const { result } = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: baseTransaction }),
      );
      // Switch to total mode (seeds from computed 100), then type an all-in 110.
      await act(async () => {
        result.current.handleEntryModeChange("total");
      });
      await act(async () => {
        result.current.handleTotalAmountChange("110");
      });
      await act(async () => {
        await result.current.handleSubmit(fakeSubmit);
      });
      expect(mockCorrectTransaction).toHaveBeenCalledWith(
        "tx-existing",
        "account-1",
        expect.objectContaining({ total_amount: 110 * MICRO, unit_price: 55 * MICRO }),
      );
    });

    // SEL-051 — the sell total is net proceeds; fees are added back to derive the unit price.
    it("sell total mode derives unit price from net proceeds plus fees", async () => {
      mockValidateDraft.mockImplementation(
        answersByMode([50 * MICRO, 90 * MICRO], [50 * MICRO, 90 * MICRO]),
      );
      mockCorrectTransaction.mockResolvedValue({ data: { id: "tx-sell" }, error: null });
      const { result } = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: sellTransaction }),
      );
      await act(async () => {
        result.current.handleChange("fees", "10");
      });
      await act(async () => {
        result.current.handleEntryModeChange("total");
      });
      await act(async () => {
        result.current.handleTotalAmountChange("90");
      });
      await act(async () => {
        await result.current.handleSubmit(fakeSubmit);
      });
      expect(mockCorrectTransaction).toHaveBeenCalledWith(
        "tx-sell",
        "account-1",
        expect.objectContaining({ total_amount: 90 * MICRO, unit_price: 50 * MICRO }),
      );
    });

    // TRX-061 — switching back to price mode seeds the unit price the check derived
    it("seeds the unit-price field from the check when switching back to price mode", async () => {
      mockValidateDraft.mockImplementation(
        answersByMode([50 * MICRO, 100 * MICRO], [55 * MICRO, 110 * MICRO]),
      );
      const { result } = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: baseTransaction }),
      );
      await act(async () => {
        result.current.handleEntryModeChange("total");
      });
      await act(async () => {
        result.current.handleTotalAmountChange("110");
      });
      await waitFor(() => expect(result.current.unitPriceDisplay).toBe("55,000"));
      await act(async () => {
        result.current.handleEntryModeChange("price");
      });
      expect(result.current.formData.unitPrice).toBe("55.000");
    });

    // TRX-063 — a correction with a problem is not sent; the problem becomes the error
    it("does not send a correction the check rejects", async () => {
      mockValidateDraft.mockResolvedValue({
        status: "error",
        error: { code: "QuantityNotPositive" },
      });
      const { result } = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: baseTransaction }),
      );
      await waitFor(() => expect(mockValidateDraft).toHaveBeenCalled());
      await act(async () => {}); // the check's answer lands
      await act(async () => {
        await result.current.handleSubmit(fakeSubmit);
      });
      expect(mockCorrectTransaction).not.toHaveBeenCalled();
      expect(result.current.error).toEqual({ key: "error.QuantityNotPositive" });
    });

    // TRX-060 — a purchase total below its included fees is rejected inline.
    it("flags a purchase total below fees and blocks submit", async () => {
      mockValidateDraft.mockImplementation(async (draft: TransactionDraft) =>
        draft.entered.mode === "Total" && draft.entered.total < draft.entered.fees
          ? { status: "error", error: { code: "TotalAmountBelowFees" } }
          : fakeDraftCheck(draft),
      );
      const { result } = renderHook(() =>
        useEditTransactionModal({ referenceOf, transaction: baseTransaction }),
      );
      await act(async () => {
        result.current.handleChange("fees", "20");
      });
      await act(async () => {
        result.current.handleEntryModeChange("total");
      });
      await act(async () => {
        result.current.handleTotalAmountChange("10");
      });
      expect(result.current.fieldErrors.total).toBeDefined();
      expect(result.current.problemHint).toBeNull();
      expect(result.current.isFormValid).toBe(false);
    });
  });
});
