import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useReturnOfCapital } from "./useReturnOfCapital";

const { mockRecord, mockShowSnackbar } = vi.hoisted(() => ({
  mockRecord: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("./gateway", () => ({
  returnOfCapitalGateway: { recordReturnOfCapital: mockRecord },
}));
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));
vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn() } }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const submit = { preventDefault: vi.fn() } as unknown as React.FormEvent;
const heldAssets = [
  { assetId: "a-ardent", assetName: "Ardent Industries", assetCurrency: "EUR" },
  { assetId: "a-cascade", assetName: "Cascade Robotics", assetCurrency: "USD" },
];
const onSubmitSuccess = vi.fn();
const onRecorded = vi.fn();
const PROPS = {
  accountId: "acc-1",
  accountCurrency: "EUR",
  heldAssets,
  onSubmitSuccess,
  onRecorded,
};

type Form = ReturnType<typeof useReturnOfCapital>;
const fill = (result: { current: Form }, fields: Record<string, string>) => {
  for (const [field, value] of Object.entries(fields)) {
    act(() => result.current.handleChange(field as "amount", value));
  }
};

describe("useReturnOfCapital (#554's mock)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockRecord.mockResolvedValue({ status: "ok", data: null });
  });

  // ROC-S1 — an asset in the account's currency: the total received, with no rate.
  it("records the total received for an asset in the account's currency", async () => {
    const { result } = renderHook(() => useReturnOfCapital(PROPS));
    fill(result, { assetId: "a-ardent", date: "2026-05-12", amount: "30", note: "from capital" });

    expect(result.current.showCurrencyChoice).toBe(false);
    expect(result.current.showExchangeRate).toBe(false);
    await act(() => result.current.handleSubmit(submit));

    expect(mockRecord).toHaveBeenCalledWith({
      account_id: "acc-1",
      asset_id: "a-ardent",
      date: "2026-05-12",
      amount_micros: 30_000_000,
      currency: "EUR",
      exchange_rate: null,
      note: "from capital",
    });
    expect(mockShowSnackbar).toHaveBeenCalledWith("return_of_capital.recorded", "success");
    expect(onSubmitSuccess).toHaveBeenCalledTimes(1);
  });

  // ROC-S7 — an asset in dollars: the total in dollars at the rate typed.
  it("asks a rate for an asset in another currency and sends it", async () => {
    const { result } = renderHook(() => useReturnOfCapital(PROPS));
    fill(result, { assetId: "a-cascade", date: "2026-05-12", amount: "45" });

    expect(result.current.amountCurrency).toBe("USD");
    expect(result.current.showExchangeRate).toBe(true);
    // No rate typed yet: nothing is recorded.
    expect(result.current.isFormValid).toBe(false);
    await act(() => result.current.handleSubmit(submit));
    expect(mockRecord).not.toHaveBeenCalled();

    fill(result, { exchangeRate: "0.92" });
    await act(() => result.current.handleSubmit(submit));
    expect(mockRecord).toHaveBeenCalledWith(
      expect.objectContaining({
        amount_micros: 45_000_000,
        currency: "USD",
        exchange_rate: 920_000,
        note: null,
      }),
    );
  });

  // ROC-010 — typed as the account received it: none is asked nor sent, even
  // when one had been typed before.
  it("sends no rate for a total in the account's currency", async () => {
    const { result } = renderHook(() => useReturnOfCapital(PROPS));
    fill(result, {
      assetId: "a-cascade",
      date: "2026-05-12",
      amount: "41.4",
      exchangeRate: "0.92",
    });
    act(() => result.current.setAmountInAccountCurrency(true));

    expect(result.current.amountCurrency).toBe("EUR");
    expect(result.current.showExchangeRate).toBe(false);
    await act(() => result.current.handleSubmit(submit));
    expect(mockRecord).toHaveBeenCalledWith(
      expect.objectContaining({ amount_micros: 41_400_000, currency: "EUR", exchange_rate: null }),
    );
  });

  // TRX-023A — a rate typed for another asset is not proposed for this one.
  it("forgets the rate when the asset changes", () => {
    const { result } = renderHook(() => useReturnOfCapital(PROPS));
    fill(result, { assetId: "a-cascade", exchangeRate: "0.92" });
    fill(result, { assetId: "a-ardent" });
    expect(result.current.formData.exchangeRate).toBe("");
  });

  // ROC-S6 — the core's refusal is said in the form, which stays open.
  it("keeps the form open on a refusal and says why", async () => {
    mockRecord.mockResolvedValue({
      status: "error",
      error: { code: "ReturnOfCapitalBeforeHolding" },
    });
    const { result } = renderHook(() => useReturnOfCapital(PROPS));
    fill(result, { assetId: "a-ardent", date: "2026-05-12", amount: "30" });
    await act(() => result.current.handleSubmit(submit));

    expect(result.current.error).toEqual({ key: "return_of_capital.error_not_held_on_date" });
    expect(onSubmitSuccess).not.toHaveBeenCalled();
    expect(mockShowSnackbar).not.toHaveBeenCalled();
    expect(result.current.formData.amount).toBe("30");
  });

  // "Record & add another": the asset and the date stay, the rest is cleared, the form
  // stays open.
  it("records and keeps the asset and the date for the next one", async () => {
    const { result } = renderHook(() => useReturnOfCapital(PROPS));
    fill(result, {
      assetId: "a-cascade",
      date: "2026-05-12",
      amount: "45",
      exchangeRate: "0.92",
      note: "first",
    });
    await act(() => result.current.handleAddAnother());

    expect(onRecorded).toHaveBeenCalledTimes(1);
    expect(onSubmitSuccess).not.toHaveBeenCalled();
    expect(result.current.formData).toEqual({
      assetId: "a-cascade",
      date: "2026-05-12",
      amount: "",
      exchangeRate: "",
      note: "",
    });
  });
});
