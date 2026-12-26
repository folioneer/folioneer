import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { logger } from "@/lib/logger";
import { todayIso } from "@/ui/format/date";
import { useAccountFee } from "./useAccountFee";

const { mockRecordAccountFee, mockCorrectTransaction, mockShowSnackbar } = vi.hoisted(() => ({
  mockRecordAccountFee: vi.fn(),
  mockCorrectTransaction: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    correctTransaction: mockCorrectTransaction,
  },
}));

vi.mock("./gateway", () => ({
  accountFeeGateway: { recordAccountFee: mockRecordAccountFee },
}));

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key}::${JSON.stringify(opts)}` : key,
    i18n: { language: "en" },
  }),
}));

const fakeSubmit = { preventDefault: vi.fn() } as unknown as React.FormEvent;

describe("useAccountFee (AFE-010/020)", () => {
  beforeEach(() => {
    localStorage.clear();
    mockRecordAccountFee.mockReset();
    mockShowSnackbar.mockReset();
    vi.mocked(logger.error).mockClear();
  });

  // AFE-010 — initial state
  it("initial state has today's date and blank amount/note", () => {
    const { result } = renderHook(() => useAccountFee({ accountId: "account-1" }));
    expect(result.current.formData.date).toBe(todayIso());
    expect(result.current.formData.amount).toBe("");
  });

  // AFE-010 — empty amount → invalid
  it("isFormValid false when amount blank", () => {
    const { result } = renderHook(() => useAccountFee({ accountId: "account-1" }));
    expect(result.current.isFormValid).toBe(false);
  });

  // AFE-020 — happy path
  it("submits and fires success snackbar on success", async () => {
    mockRecordAccountFee.mockResolvedValue({ status: "ok", data: { id: "tx-1" } });
    const onSubmitSuccess = vi.fn();
    const { result } = renderHook(() => useAccountFee({ accountId: "account-1", onSubmitSuccess }));

    act(() => result.current.handleChange("amount", "75.25"));
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockRecordAccountFee).toHaveBeenCalledWith(
      expect.objectContaining({
        account_id: "account-1",
        amount_micros: 75_250_000,
      }),
    );
    expect(mockShowSnackbar).toHaveBeenCalledWith("account_fee.recorded", "success");
    expect(onSubmitSuccess).toHaveBeenCalled();
  });

  // #1226 — the form opens with the note of the last fee recorded in that account.
  it("offers the note of the last fee recorded in the account, and there alone", async () => {
    mockRecordAccountFee.mockResolvedValue({ status: "ok", data: { id: "tx-1" } });
    const first = renderHook(() => useAccountFee({ accountId: "account-1" }));
    expect(first.result.current.formData.note).toBe("");
    act(() => first.result.current.handleChange("amount", "48"));
    act(() => first.result.current.handleChange("note", "Custody fees"));
    await act(async () => {
      await first.result.current.handleSubmit(fakeSubmit);
    });

    const again = renderHook(() => useAccountFee({ accountId: "account-1" }));
    expect(again.result.current.formData.note).toBe("Custody fees");
    const elsewhere = renderHook(() => useAccountFee({ accountId: "account-2" }));
    expect(elsewhere.result.current.formData.note).toBe("");
  });

  it("keeps the note it had when the fee is refused", async () => {
    mockRecordAccountFee.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });
    const { result } = renderHook(() => useAccountFee({ accountId: "account-1" }));
    act(() => result.current.handleChange("amount", "48"));
    act(() => result.current.handleChange("note", "Custody fees"));
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    const again = renderHook(() => useAccountFee({ accountId: "account-1" }));
    expect(again.result.current.formData.note).toBe("");
  });

  // AFE-020 — InsufficientCash includes balance + currency in inline error
  it("renders InsufficientCash inline error with balance + currency interpolation", async () => {
    mockRecordAccountFee.mockResolvedValue({
      status: "error",
      error: {
        code: "InsufficientCash",
        current_balance_micros: 50_000_000,
        currency: "EUR",
      },
    });
    const { result } = renderHook(() => useAccountFee({ accountId: "account-1" }));

    act(() => result.current.handleChange("amount", "999"));
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(result.current.error).toEqual({
      key: "cash.insufficient_cash_inline",
      vars: { balance: "50,00", currency: "EUR" },
    });
  });

  // AFE-010 — generic backend error code surfaced as error.<code>
  it("surfaces generic backend error code", async () => {
    mockRecordAccountFee.mockResolvedValue({
      status: "error",
      error: { code: "AmountNotPositive" },
    });
    const { result } = renderHook(() => useAccountFee({ accountId: "account-1" }));

    act(() => result.current.handleChange("amount", "100"));
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(result.current.error).toEqual({ key: "error.AmountNotPositive" });
  });

  // DatabaseError path — the presenter maps to error.DatabaseError; logger keeps
  // the full payload server-side via tracing for triage outside the user-visible message.
  it("logs full error and maps DatabaseError to inline i18n key", async () => {
    mockRecordAccountFee.mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const { result } = renderHook(() => useAccountFee({ accountId: "account-1" }));

    act(() => result.current.handleChange("amount", "100"));
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(result.current.error).toEqual({ key: "error.DatabaseError" });
    expect(logger.error).toHaveBeenCalledWith("[useAccountFee] submit failed", {
      error: { code: "DatabaseError" },
    });
    expect(mockShowSnackbar).not.toHaveBeenCalled();
  });
});

// ---------------------------------------------------------------------------
// AFE-030 — edit mode: prefill from the existing fee + persist via
// correct_transaction (not record_account_fee), with the "updated" snackbar.
// ---------------------------------------------------------------------------
const editedFee = {
  id: "tx-fee-1",
  account_id: "account-1",
  asset_id: "system-cash-eur",
  transaction_type: "AccountFee",
  date: "2026-05-10",
  quantity: "120",
  unit_price: 1_000_000,
  exchange_rate: 1_000_000,
  fees: 0,
  total_amount: 120_000_000,
  note: null,
  realized_pnl: null,
  created_at: "2026-05-10T00:00:00Z",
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
} as const;

describe("useAccountFee — edit mode (AFE-030)", () => {
  beforeEach(() => {
    mockRecordAccountFee.mockReset();
    mockCorrectTransaction.mockReset();
    mockShowSnackbar.mockReset();
  });

  // DEBT-073 — an amount recorded with more than three decimals fills the form as it is.
  it("fills the amount with every recorded decimal", () => {
    const { result } = renderHook(() =>
      useAccountFee({
        accountId: "account-1",
        editTransaction: { ...editedFee, quantity: "500.123456", total_amount: 500_123_456 },
      }),
    );
    expect(result.current.formData.amount).toBe("500.123456");
  });

  it("prefills the form from the edited fee (date, amount)", () => {
    const { result } = renderHook(() =>
      useAccountFee({ accountId: "account-1", editTransaction: editedFee }),
    );
    expect(result.current.formData.date).toBe("2026-05-10");
    expect(result.current.formData.amount).toBe("120.000");
    expect(result.current.formData.note).toBe("");
  });

  it("submits via correctTransaction (not recordAccountFee) and shows the updated snackbar", async () => {
    mockCorrectTransaction.mockResolvedValue({ status: "ok", data: { id: "tx-fee-1" } });
    const { result } = renderHook(() =>
      useAccountFee({ accountId: "account-1", editTransaction: editedFee }),
    );

    act(() => result.current.handleChange("amount", "90"));
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(mockRecordAccountFee).not.toHaveBeenCalled();
    expect(mockCorrectTransaction).toHaveBeenCalledWith(
      "tx-fee-1",
      "account-1",
      expect.objectContaining({ date: "2026-05-10", quantity: "90" }),
    );
    expect(mockShowSnackbar).toHaveBeenCalledWith("account_fee.updated", "success");
  });

  it("falls back to the Unknown error when the gateway throws", async () => {
    mockCorrectTransaction.mockRejectedValue(new Error("ipc down"));
    const { result } = renderHook(() =>
      useAccountFee({ accountId: "account-1", editTransaction: editedFee }),
    );

    act(() => result.current.handleChange("amount", "10"));
    await act(async () => {
      await result.current.handleSubmit(fakeSubmit);
    });

    expect(result.current.error).toEqual({ key: "error.Unknown" });
  });
});
