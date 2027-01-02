import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TransactionDraft } from "@/bindings";
import { setDisplayLocale } from "@/lib/displayLocale";
import { logger } from "@/lib/logger";
import { formatAmount } from "@/lib/shownFigures";
import { todayIso } from "@/ui/format/date";
import { useSellTransaction } from "./useSellTransaction";

const { mockSellHolding, mockRecordAssetPrice, mockGetSnapshot, mockValidateDraft } = vi.hoisted(
  () => ({
    mockSellHolding: vi.fn(),
    mockValidateDraft: vi.fn(),
    mockRecordAssetPrice: vi.fn(),
    mockGetSnapshot: vi.fn(),
  }),
);

vi.mock("@/features/transactions/useTransactions", () => ({
  useTransactions: () => ({
    buyHolding: vi.fn(),
    sellHolding: mockSellHolding,
    correctTransaction: vi.fn(),
    cancelTransaction: vi.fn(),
    getTransactions: vi.fn(),
  }),
}));

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    recordAssetPrice: mockRecordAssetPrice,
    getHoldingSnapshotAsOf: mockGetSnapshot,
    validateTransactionDraft: mockValidateDraft,
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: { max?: string }) => (opts?.max ? `${key}:${opts.max}` : key),
    i18n: { language: "en" },
  }),
}));

// The draft check (TRX-062) is the backend's: this stand-in reports a missing account, asset
// or date, echoes a typed unit price, and otherwise returns fixed figures.
const fakeDraftCheck = async (draft: TransactionDraft) => {
  if (!draft.account_id) return { status: "error", error: { code: "AccountMissing" } };
  if (!draft.asset_id) return { status: "error", error: { code: "AssetMissing" } };
  if (!draft.date) return { status: "error", error: { code: "DateMissing" } };
  const unit_price = draft.entered.mode === "UnitPrice" ? draft.entered.unit_price : 7_000_000;
  return { status: "ok", data: { unit_price, total_amount: 42_000_000, realized_pnl: null } };
};

const answers = (unit_price: number, total_amount: number) => ({
  status: "ok",
  data: { unit_price, total_amount, realized_pnl: null },
});
const oversell = {
  status: "error",
  error: { code: "Oversell", available: "1", requested: "2" },
};

const fakeSubmit = { preventDefault: vi.fn() } as unknown as React.FormEvent;

const BASE_PROPS = {
  accountId: "account-1",
  assetId: "asset-1",
  assetReference: "AAPL",
  holdingQuantity: "3", // 3 units
  showExchangeRate: false,
};

afterEach(() => {
  setDisplayLocale("fr");
});

describe("useSellTransaction", () => {
  beforeEach(() => {
    localStorage.clear();
    mockSellHolding.mockReset();
    mockRecordAssetPrice.mockReset();
    mockGetSnapshot.mockReset();
    mockValidateDraft.mockReset().mockImplementation(fakeDraftCheck);
    mockGetSnapshot.mockResolvedValue({ status: "ok", data: { quantity: "0", average_price: 0 } });
  });

  // TDI-030 — the gain shown is the one the draft check returns; the form computes none.
  it("shows the gain the draft check returns", async () => {
    mockValidateDraft.mockResolvedValue({
      status: "ok",
      data: { unit_price: 150_000_000, total_amount: 150_000_000, realized_pnl: 50_000_000 },
    });
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));
    await act(async () => {
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "150");
    });
    await waitFor(() => expect(result.current.potentialPnl?.raw).toBe(50_000_000));
    expect(result.current.potentialPnl?.formatted).toBe(formatAmount(50_000_000));

    // A loss is shown as the core returns it.
    mockValidateDraft.mockResolvedValue({
      status: "ok",
      data: { unit_price: 60_000_000, total_amount: 60_000_000, realized_pnl: -40_000_000 },
    });
    await act(async () => result.current.handleChange("unitPrice", "60"));
    await waitFor(() => expect(result.current.potentialPnl?.raw).toBe(-40_000_000));
  });

  it("num_s2 gives the most that can be sold whole, and sells all of it", async () => {
    setDisplayLocale("en");
    mockValidateDraft.mockImplementation(fakeDraftCheck);
    mockSellHolding.mockResolvedValue({ data: {}, error: null });
    const { result } = renderHook(() =>
      useSellTransaction({ ...BASE_PROPS, holdingQuantity: "0.01234567" }),
    );
    expect(result.current.maxQuantityDisplay).toBe("0.01234567");
    await act(async () => {
      result.current.handleChange("quantity", result.current.maxQuantityDisplay);
      result.current.handleChange("unitPrice", "58210");
    });
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(async () => result.current.handleSubmit(fakeSubmit));
    expect(mockSellHolding).toHaveBeenCalledWith(
      expect.objectContaining({ quantity: "0.01234567" }),
    );
  });

  it("num_s3 sells nothing when a little more than what is held is asked", async () => {
    mockValidateDraft.mockResolvedValue({
      status: "error",
      error: { code: "Oversell", available: "0.01234567", requested: "0.01234568" },
    });
    const { result } = renderHook(() =>
      useSellTransaction({ ...BASE_PROPS, holdingQuantity: "0.01234567" }),
    );
    await act(async () => {
      result.current.handleChange("quantity", "0.01234568");
      result.current.handleChange("unitPrice", "58210");
    });
    await act(async () => result.current.handleSubmit(fakeSubmit));
    expect(result.current.isFormValid).toBe(false);
    expect(mockSellHolding).not.toHaveBeenCalled();
  });

  // TDI-030 — in total-entry mode the gain is still the core's, for the typed total.
  it("shows the core's gain for a typed total", async () => {
    mockValidateDraft.mockImplementation(async (draft: TransactionDraft) => ({
      status: "ok",
      data:
        draft.entered.mode === "Total"
          ? { unit_price: 75_000_000, total_amount: 150_000_000, realized_pnl: 30_000_000 }
          : { unit_price: 1_000_000, total_amount: 1_000_000, realized_pnl: null },
    }));
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));
    await act(async () => {
      result.current.handleChange("quantity", "2");
      result.current.setEntryMode("total");
    });
    await act(async () => result.current.handleTotalAmountChange("150"));

    await waitFor(() => expect(result.current.potentialPnl?.raw).toBe(30_000_000));
  });

  // NUM-002 — a figure already shown follows a change of language at once.
  it("#1552 writes the gain in the new language at once", async () => {
    mockValidateDraft.mockResolvedValue({
      status: "ok",
      data: { unit_price: 150_000_000, total_amount: 150_000_000, realized_pnl: 50_000_000 },
    });
    setDisplayLocale("en");
    const { result, rerender } = renderHook(() => useSellTransaction(BASE_PROPS));
    await act(async () => {
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "150");
    });
    await waitFor(() => expect(result.current.potentialPnl?.formatted).toBe("50.00"));
    act(() => setDisplayLocale("fr"));
    rerender();
    expect(result.current.potentialPnl?.formatted).toBe("50,00");
  });

  // TDI-031 — while the check of what was just typed is unanswered, no gain is shown:
  // never the figure of the previous quantity.
  it("hides the gain while a new check is unanswered", async () => {
    mockValidateDraft.mockResolvedValue({
      status: "ok",
      data: { unit_price: 150_000_000, total_amount: 150_000_000, realized_pnl: 50_000_000 },
    });
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));
    await act(async () => {
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "150");
    });
    await waitFor(() => expect(result.current.potentialPnl?.raw).toBe(50_000_000));

    let answer: (value: unknown) => void = () => {};
    mockValidateDraft.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    await act(async () => result.current.handleChange("quantity", "2"));
    expect(result.current.potentialPnl).toBeNull();

    await act(async () =>
      answer({
        status: "ok",
        data: { unit_price: 150_000_000, total_amount: 300_000_000, realized_pnl: 100_000_000 },
      }),
    );
    await waitFor(() => expect(result.current.potentialPnl?.raw).toBe(100_000_000));
  });

  // TDI-031 — no gain is shown when the check returns none (nothing held at that date,
  // no price yet), nor while the draft has a problem — whatever the as-of snapshot says.
  it("shows no gain when the draft check returns none", async () => {
    mockGetSnapshot.mockResolvedValue({
      status: "ok",
      data: { quantity: "2", average_price: 100_000_000 },
    });
    mockValidateDraft.mockResolvedValue({
      status: "ok",
      data: { unit_price: 150_000_000, total_amount: 150_000_000, realized_pnl: null },
    });
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));
    await waitFor(() => expect(result.current.averageCostAsOfDate).not.toBeNull());
    await act(async () => {
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "150");
    });
    expect(result.current.potentialPnl).toBeNull();

    mockValidateDraft.mockResolvedValue(oversell);
    await act(async () => result.current.handleChange("quantity", "9"));
    expect(result.current.potentialPnl).toBeNull();
  });

  // SEL-023 / TRX-063 — the form shows the net proceeds the draft check returns
  it("shows the net proceeds the draft check returns (SEL-023)", async () => {
    mockValidateDraft.mockResolvedValue(answers(50_000_000, 95_000_000));
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.handleChange("quantity", "2");
      result.current.handleChange("unitPrice", "50");
      result.current.handleChange("exchangeRate", "1");
      result.current.handleChange("fees", "5");
    });

    expect(mockValidateDraft).toHaveBeenLastCalledWith(
      expect.objectContaining({ kind: "Sell", quantity: "2", correcting: null }),
    );
    expect(result.current.totalAmountDisplay).toBe("95,00");
  });

  // SEL-022 — oversell guard: quantity > holdingQuantity → form invalid
  it("marks form invalid when quantity exceeds holding (SEL-022)", async () => {
    mockValidateDraft.mockResolvedValue(oversell);
    const { result } = renderHook(() =>
      useSellTransaction({ ...BASE_PROPS, holdingQuantity: "1" }),
    );

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "2"); // 2 > 1 unit held
      result.current.handleChange("unitPrice", "50");
      result.current.handleChange("exchangeRate", "1");
      result.current.handleChange("fees", "0");
    });

    expect(result.current.isFormValid).toBe(false);
  });

  // SEL-022 — oversell sets the error key on submit attempt
  it("sets oversell error key on submit when quantity exceeds holding (SEL-022)", async () => {
    mockValidateDraft.mockResolvedValue(oversell);
    const onSubmitSuccess = vi.fn();
    const { result } = renderHook(() =>
      useSellTransaction({
        ...BASE_PROPS,
        holdingQuantity: "1",
        onSubmitSuccess,
      }),
    );

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "2");
      result.current.handleChange("unitPrice", "50");
      result.current.handleChange("exchangeRate", "1");
      result.current.handleChange("fees", "0");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    // SEL-046 — the oversell names what was held of the asset on the sale's date.
    expect(result.current.error).toEqual({
      key: "transaction.error_over_held_on",
      vars: { held: "1", reference: "AAPL", date: "6/1/2024" },
    });
    expect(result.current.fieldErrors.quantity).toEqual(result.current.error);
    expect(mockSellHolding).not.toHaveBeenCalled();
    expect(onSubmitSuccess).not.toHaveBeenCalled();
  });

  // SEL-046 — a sale refused at saving for lack of units shows under the quantity,
  // naming the date, and holds until the quantity or the date changes.
  it("shows a closed position refused at saving under the quantity", async () => {
    mockValidateDraft.mockImplementation(fakeDraftCheck);
    mockSellHolding.mockResolvedValue({
      data: null,
      error: { key: "error.ClosedPosition" },
      refusal: { code: "ClosedPosition" },
    });
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));
    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "50");
    });
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });
    expect(result.current.fieldErrors.quantity).toEqual({
      key: "transaction.error_none_held_on",
      vars: { reference: "AAPL", date: "6/1/2024" },
    });
    expect(result.current.error).toBeNull();
    expect(result.current.isFormValid).toBe(false);
    await act(async () => result.current.handleChange("quantity", "0.5"));
    expect(result.current.fieldErrors.quantity).toBeUndefined();

    // A date change clears it too.
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });
    expect(result.current.fieldErrors.quantity).toBeDefined();
    await act(async () => result.current.handleChange("date", "2024-06-02"));
    expect(result.current.fieldErrors.quantity).toBeUndefined();
  });

  // Submit calls sellHolding (not addTransaction with transaction_type)
  it("submits via sellHolding with correct DTO fields", async () => {
    mockSellHolding.mockResolvedValue({ data: { id: "tx-1" }, error: null });
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "100");
      result.current.handleChange("exchangeRate", "1");
      result.current.handleChange("fees", "0");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockSellHolding).toHaveBeenCalledWith(
      expect.objectContaining({
        account_id: "account-1",
        asset_id: "asset-1",
        quantity: "1",
        unit_price: 100_000_000,
      }),
    );
  });

  // SEL-050 — the mode defaults to unit-price entry and sends total_amount: null
  it("sends total_amount: null in the default price mode", async () => {
    mockSellHolding.mockResolvedValue({ data: { id: "tx-p" }, error: null });
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));
    expect(result.current.entryMode).toBe("price");

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "100");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockSellHolding).toHaveBeenCalledWith(
      expect.objectContaining({ total_amount: null, unit_price: 100_000_000 }),
    );
  });

  // SEL-050 — total mode sends the typed net proceeds and the unit price the check derived
  it("sends the typed total_amount and the derived unit_price in total mode", async () => {
    mockValidateDraft.mockResolvedValue(answers(150_000_000, 140_000_000));
    mockSellHolding.mockResolvedValue({ data: { id: "tx-t" }, error: null });
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.setEntryMode("total");
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("fees", "10");
      result.current.handleTotalAmountChange("140");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockSellHolding).toHaveBeenCalledWith(
      expect.objectContaining({
        total_amount: 140_000_000,
        unit_price: 150_000_000,
        quantity: "1",
        fees: 10_000_000,
      }),
    );
  });

  // SEL-050 — the derived price display falls back to "—" while the draft has a problem
  it("shows an em dash for the derived unit price while the draft has a problem", async () => {
    mockValidateDraft.mockResolvedValue({
      status: "error",
      error: { code: "QuantityNotPositive" },
    });
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.setEntryMode("total");
      result.current.handleTotalAmountChange("140");
    });

    expect(result.current.unitPriceDisplay).toBe("—");
  });

  // SEL-050 — switching price → total seeds the total input from the computed proceeds
  it("seeds the total input from the computed proceeds when switching to total mode", async () => {
    mockValidateDraft.mockResolvedValue(answers(50_000_000, 95_000_000));
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.handleChange("quantity", "2");
      result.current.handleChange("unitPrice", "50");
      result.current.handleChange("fees", "5");
    });

    await act(async () => {
      result.current.setEntryMode("total");
    });

    expect(result.current.entryMode).toBe("total");
    expect(result.current.totalAmountInput).toBe("95");
  });

  // SEL-050 — switching total → price seeds the unit-price field from the derived price
  it("seeds the unit-price field from the derived price when switching back to price mode", async () => {
    mockValidateDraft.mockResolvedValue(answers(75_000_000, 140_000_000));
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.setEntryMode("total");
    });
    await act(async () => {
      result.current.handleChange("quantity", "2");
      result.current.handleChange("fees", "10");
      result.current.handleTotalAmountChange("140");
    });

    await act(async () => {
      result.current.setEntryMode("price");
    });

    expect(result.current.entryMode).toBe("price");
    expect(result.current.formData.unitPrice).toBe("75");
  });

  // SEL-022 — the oversell guard still applies in total mode
  it("keeps the oversell guard in total mode", async () => {
    mockValidateDraft.mockResolvedValue(oversell);
    const { result } = renderHook(() =>
      useSellTransaction({ ...BASE_PROPS, holdingQuantity: "1" }),
    );

    await act(async () => {
      result.current.setEntryMode("total");
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "2"); // 2 > 1 unit held
      result.current.handleTotalAmountChange("140");
    });

    expect(result.current.isFormValid).toBe(false);
  });

  // Backend error keeps modal open, sets error, does not call onSubmitSuccess
  it("sets error on backend failure and does not call onSubmitSuccess", async () => {
    mockSellHolding.mockResolvedValue({ data: null, error: { key: "error.DatabaseError" } });
    const onSubmitSuccess = vi.fn();
    const { result } = renderHook(() => useSellTransaction({ ...BASE_PROPS, onSubmitSuccess }));

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "100");
      result.current.handleChange("exchangeRate", "1");
      result.current.handleChange("fees", "0");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(result.current.error).toEqual({ key: "error.DatabaseError" });
    expect(onSubmitSuccess).not.toHaveBeenCalled();
  });

  // SEL-011 — accountId and assetId are pre-filled from props (read-only)
  it("initialises formData accountId and assetId from props (SEL-011)", () => {
    const { result } = renderHook(() =>
      useSellTransaction({
        ...BASE_PROPS,
        accountId: "acc-42",
        assetId: "ast-99",
      }),
    );
    expect(result.current.formData.accountId).toBe("acc-42");
    expect(result.current.formData.assetId).toBe("ast-99");
  });

  // SEL-029 — default form values: date=today, fees=0, the rate as TRX-023A
  it("initialises defaults: date=today, a rate of 1 within one currency, fees=0 (SEL-029)", () => {
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));
    const expectedToday = todayIso();
    expect(result.current.formData.date).toBe(expectedToday);
    expect(result.current.formData.exchangeRate).toBe("1");
    expect(result.current.formData.fees).toBe("0");
  });

  // TRX-023A — between two currencies the rate starts empty: the check gets none, and the
  // one typed is recorded.
  it("proposes no rate between two currencies and records the one typed", async () => {
    mockSellHolding.mockResolvedValue({ data: { id: "tx-1" }, error: null });
    const { result } = renderHook(() =>
      useSellTransaction({ ...BASE_PROPS, showExchangeRate: true }),
    );
    expect(result.current.formData.exchangeRate).toBe("");
    await waitFor(() =>
      expect(mockValidateDraft).toHaveBeenLastCalledWith(
        expect.objectContaining({ entered: expect.objectContaining({ exchange_rate: 0 }) }),
      ),
    );

    await act(async () => result.current.handleChange("exchangeRate", "1.08"));
    await act(async () => result.current.handleSubmit(fakeSubmit));
    expect(mockSellHolding).toHaveBeenCalledWith(
      expect.objectContaining({ exchange_rate: 1_080_000 }),
    );
  });

  // SEL-036 — when exchange rate field is hidden (currencies match), a rate of 1 is submitted
  it("submits a rate of 1 when none is asked for (SEL-036)", async () => {
    mockSellHolding.mockResolvedValue({ data: { id: "tx-3" }, error: null });
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "100");
      result.current.handleChange("fees", "0");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockSellHolding).toHaveBeenCalledWith(
      expect.objectContaining({ exchange_rate: 1_000_000 }),
    );
  });

  // Success calls onSubmitSuccess
  it("calls onSubmitSuccess on successful submit", async () => {
    mockSellHolding.mockResolvedValue({ data: { id: "tx-2" }, error: null });
    const onSubmitSuccess = vi.fn();
    const { result } = renderHook(() => useSellTransaction({ ...BASE_PROPS, onSubmitSuccess }));

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "100");
      result.current.handleChange("exchangeRate", "1");
      result.current.handleChange("fees", "0");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(result.current.error).toBeNull();
    expect(onSubmitSuccess).toHaveBeenCalledTimes(1);
  });

  // MKT-052 — recordPrice defaults to global toggle value at hook mount
  it("recordPrice defaults to false when localStorage auto_record_price is absent", () => {
    localStorage.removeItem("auto_record_price");
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));
    expect(result.current.recordPrice).toBe(false);
  });

  // MKT-052 — recordPrice is true at mount when localStorage key is "true"
  it("recordPrice defaults to true when localStorage auto_record_price is true", () => {
    localStorage.setItem("auto_record_price", "true");
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));
    expect(result.current.recordPrice).toBe(true);
  });

  // MKT-053 — snapshot at mount: mutating localStorage after mount does not change recordPrice
  it("does not change recordPrice when localStorage is mutated after mount (snapshot semantics)", () => {
    localStorage.removeItem("auto_record_price");
    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    expect(result.current.recordPrice).toBe(false);

    localStorage.setItem("auto_record_price", "true");

    expect(result.current.recordPrice).toBe(false);
  });

  // MKT-054 — calls recordAssetPrice when recordPrice is true and price is non-zero
  it("calls recordAssetPrice when recordPrice is true and price is non-zero", async () => {
    localStorage.setItem("auto_record_price", "true");
    mockSellHolding.mockResolvedValue({
      data: { id: "tx-sell-1" },
      error: null,
    });
    mockRecordAssetPrice.mockResolvedValue({ status: "ok", data: null });

    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "100");
      result.current.handleChange("exchangeRate", "1");
      result.current.handleChange("fees", "0");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockRecordAssetPrice).toHaveBeenCalledWith("asset-1", "2024-06-01", 100);
  });

  // MKT-062 — a price the core refuses leaves a warning in the log.
  it("warns in the log when the price is refused (MKT-062)", async () => {
    const refusal = { code: "DateInFuture" };
    const warn = vi.spyOn(logger, "warn");
    localStorage.setItem("auto_record_price", "true");
    mockSellHolding.mockResolvedValue({
      data: { id: "tx-sell-1" },
      error: null,
    });
    mockRecordAssetPrice.mockResolvedValue({ status: "error", error: refusal });

    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "100");
      result.current.handleChange("exchangeRate", "1");
      result.current.handleChange("fees", "0");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(warn).toHaveBeenCalledWith("Failed to record asset price after sell", {
      error: refusal,
    });
  });

  // MKT-054 — does not call recordAssetPrice when recordPrice is false
  it("does not call recordAssetPrice when recordPrice is false", async () => {
    localStorage.removeItem("auto_record_price");
    mockSellHolding.mockResolvedValue({
      data: { id: "tx-sell-2" },
      error: null,
    });

    const { result } = renderHook(() => useSellTransaction(BASE_PROPS));

    await act(async () => {
      result.current.handleChange("date", "2024-06-01");
      result.current.handleChange("quantity", "1");
      result.current.handleChange("unitPrice", "100");
      result.current.handleChange("exchangeRate", "1");
      result.current.handleChange("fees", "0");
    });

    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockRecordAssetPrice).not.toHaveBeenCalled();
  });
});
