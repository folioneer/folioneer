import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { microToFormatted } from "@/lib/microUnits";
import type { EditedReturnOfCapital } from "./presenter";
import { useEditReturnOfCapital } from "./useEditReturnOfCapital";

const { mockValidateDraft, mockCorrect, mockShowSnackbar } = vi.hoisted(() => ({
  mockValidateDraft: vi.fn(),
  mockCorrect: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("../gateway", () => ({
  accountDetailsGateway: { validateTransactionDraft: mockValidateDraft },
}));
vi.mock("./gateway", () => ({
  returnOfCapitalGateway: { correctReturnOfCapital: mockCorrect },
}));
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));
vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn() } }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const returnOfCapital: EditedReturnOfCapital = {
  transactionId: "tx-roc-1",
  accountId: "acc-1",
  assetId: "a-cascade",
  date: "2026-05-12",
  amount: "45",
  exchangeRate: "0.92",
  note: "0.15 USD a share",
  amountInAccountCurrency: false,
};
const inAccountCurrency = { ...returnOfCapital, exchangeRate: "", amountInAccountCurrency: true };
const currencies = { assetCurrency: "USD", accountCurrency: "EUR" };
const submit = { preventDefault: vi.fn() } as unknown as React.FormEvent;
const onSubmitSuccess = vi.fn();

describe("useEditReturnOfCapital (ROC-030)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockValidateDraft.mockResolvedValue({
      status: "ok",
      data: { unit_price: 0, total_amount: 41_400_000, realized_pnl: null },
    });
    mockCorrect.mockResolvedValue({ status: "ok", data: null });
  });

  // TRX-062 — the form sends the draft and shows the cash the core answers; it holds no
  // formula of its own.
  it("checks the correction with the core and shows the cash it would credit", async () => {
    const { result } = renderHook(() =>
      useEditReturnOfCapital({ returnOfCapital, ...currencies, onSubmitSuccess }),
    );
    await waitFor(() => expect(result.current.isFormValid).toBe(true));

    expect(mockValidateDraft).toHaveBeenLastCalledWith({
      kind: "ReturnOfCapital",
      account_id: "acc-1",
      asset_id: "a-cascade",
      date: "2026-05-12",
      quantity: "45",
      currency: "USD",
      entered: { mode: "UnitPrice", unit_price: 0, exchange_rate: 920_000, fees: 0 },
      correcting: "tx-roc-1",
    });
    expect(result.current.totalDisplay).toBe(microToFormatted(41_400_000));
  });

  // ROC-S8 — the amount corrected goes to the return of capital's own command.
  it("saves the corrected amount through the return of capital's command", async () => {
    const { result } = renderHook(() =>
      useEditReturnOfCapital({ returnOfCapital, ...currencies, onSubmitSuccess }),
    );
    act(() => result.current.handleChange("amount", "30"));
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(() => result.current.handleSubmit(submit));

    expect(mockCorrect).toHaveBeenCalledWith({
      account_id: "acc-1",
      transaction_id: "tx-roc-1",
      date: "2026-05-12",
      amount_micros: 30_000_000,
      currency: "USD",
      exchange_rate: 920_000,
      note: "0.15 USD a share",
    });
    expect(mockShowSnackbar).toHaveBeenCalledWith("return_of_capital.updated", "success");
    expect(onSubmitSuccess).toHaveBeenCalledTimes(1);
  });

  // ROC-010 — a total in the account's currency is checked and saved with no rate.
  it("keeps a total in the account's currency, with no rate", async () => {
    const { result } = renderHook(() =>
      useEditReturnOfCapital({
        returnOfCapital: inAccountCurrency,
        ...currencies,
        onSubmitSuccess,
      }),
    );
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(() => result.current.handleSubmit(submit));

    expect(mockValidateDraft).toHaveBeenLastCalledWith(
      expect.objectContaining({
        entered: { mode: "UnitPrice", unit_price: 0, exchange_rate: 0, fees: 0 },
      }),
    );
    expect(mockCorrect).toHaveBeenCalledWith(
      expect.objectContaining({ currency: "EUR", exchange_rate: null }),
    );
  });

  // ROC-030 — the currency is corrected: in the account's, no rate goes.
  it("corrects the currency of the total", async () => {
    const { result } = renderHook(() =>
      useEditReturnOfCapital({ returnOfCapital, ...currencies, onSubmitSuccess }),
    );
    act(() => result.current.setAmountInAccountCurrency(true));
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(() => result.current.handleSubmit(submit));

    expect(mockCorrect).toHaveBeenCalledWith(
      expect.objectContaining({ currency: "EUR", exchange_rate: null }),
    );
  });

  // TRX-067 — a problem of the check is shown on the amount once typed there, and nothing
  // is saved.
  it("shows the check's problem on the amount and saves nothing", async () => {
    mockValidateDraft.mockResolvedValue({ status: "error", error: { code: "AmountNotPositive" } });
    const { result } = renderHook(() =>
      useEditReturnOfCapital({ returnOfCapital, ...currencies, onSubmitSuccess }),
    );
    act(() => result.current.handleChange("amount", "0"));
    await waitFor(() =>
      expect(result.current.fieldErrors.quantity).toEqual({ key: "error.AmountNotPositive" }),
    );

    expect(result.current.isFormValid).toBe(false);
    expect(result.current.totalDisplay).toBeNull();
    await act(() => result.current.handleSubmit(submit));
    expect(mockCorrect).not.toHaveBeenCalled();
  });

  // ROC-S9 — a refusal on saving is said beside the actions, the form staying open.
  it("says a refusal made on saving and stays open", async () => {
    mockCorrect.mockResolvedValue({
      status: "error",
      error: { code: "InsufficientCash", current_balance_micros: 12_500_000, currency: "EUR" },
    });
    const { result } = renderHook(() =>
      useEditReturnOfCapital({ returnOfCapital, ...currencies, onSubmitSuccess }),
    );
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(() => result.current.handleSubmit(submit));

    expect(result.current.error).toEqual({
      key: "cash.insufficient_cash_inline",
      vars: { balance: microToFormatted(12_500_000, 2), currency: "EUR" },
    });
    expect(onSubmitSuccess).not.toHaveBeenCalled();
  });
});
