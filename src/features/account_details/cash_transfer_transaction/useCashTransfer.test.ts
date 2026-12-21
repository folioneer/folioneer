import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { TransferDestination } from "../shared/types";
import { type CashTransferEditMode, useCashTransfer } from "./useCashTransfer";

const {
  mockRecord,
  mockCorrect,
  mockPreview,
  mockPreviewCorrection,
  mockGetTransferRate,
  mockShowSnackbar,
} = vi.hoisted(() => ({
  mockRecord: vi.fn(),
  mockCorrect: vi.fn(),
  mockPreview: vi.fn(),
  mockPreviewCorrection: vi.fn(),
  mockGetTransferRate: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    recordCashTransfer: mockRecord,
    correctCashTransfer: mockCorrect,
    previewCashTransfer: mockPreview,
    previewCashTransferCorrection: mockPreviewCorrection,
    getTransferRate: mockGetTransferRate,
  },
}));

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const fakeSubmit = { preventDefault: vi.fn() } as unknown as React.FormEvent;

const destinations: TransferDestination[] = [
  { id: "acc-savings", name: "Savings plan", currency: "EUR" },
  { id: "acc-usd", name: "US broker", currency: "USD" },
];

const editMode: CashTransferEditMode = {
  transferId: "trf-1",
  toAccountId: "acc-usd",
  initialDate: "2024-06-15",
  initialAmount: "1000.000",
  initialRate: "1.085",
  initialNote: "",
};

const ok = <T>(data: T) => ({ status: "ok" as const, data });

describe("useCashTransfer (window.md § cash-transfer-form)", () => {
  const onSubmitSuccess = vi.fn();

  beforeEach(() => {
    mockRecord.mockReset();
    mockCorrect.mockReset();
    mockPreview.mockReset();
    mockPreviewCorrection.mockReset();
    mockGetTransferRate.mockReset();
    mockShowSnackbar.mockReset();
    onSubmitSuccess.mockClear();
    localStorage.clear();
  });

  const setup = (edit?: CashTransferEditMode) =>
    renderHook(() =>
      useCashTransfer({
        accountId: "acc-broker",
        accountCurrency: "EUR",
        destinations,
        onSubmitSuccess,
        editMode: edit,
      }),
    );

  // TRF-072B — nothing is previewed before an account and an amount are given; within one
  // currency no rate is read and none is sent.
  it("previews the transfer once its account and its amount are given", async () => {
    mockPreview.mockResolvedValue(
      ok({ amount_received_micros: 1_000_000_000, exchange_rate: 1_000_000 }),
    );
    const { result } = setup();
    act(() => result.current.handleChange("date", "2024-06-15"));
    act(() => result.current.handleChange("amount", "1000"));
    expect(mockPreview).not.toHaveBeenCalled();
    expect(result.current.isFormValid).toBe(false);

    act(() => result.current.handleChange("toAccountId", "acc-savings"));
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    expect(mockPreview).toHaveBeenCalledWith({
      from_account_id: "acc-broker",
      to_account_id: "acc-savings",
      date: "2024-06-15",
      amount_micros: 1_000_000_000,
      exchange_rate: null,
      note: null,
    });
    expect(mockGetTransferRate).not.toHaveBeenCalled();
    expect(result.current.preview?.amount_received_micros).toBe(1_000_000_000);
  });

  // TRF-072 — between currencies the stored rate fills the field and is not sent: the core
  // takes it; a rate typed is sent.
  it("leaves the stored rate to the core and sends a rate typed", async () => {
    mockGetTransferRate.mockResolvedValue(ok(1_085_000));
    mockPreview.mockResolvedValue(
      ok({ amount_received_micros: 1_085_000_000, exchange_rate: 1_085_000 }),
    );
    const { result } = setup();
    act(() => result.current.handleChange("date", "2024-06-15"));
    act(() => result.current.handleChange("toAccountId", "acc-usd"));
    await waitFor(() => expect(result.current.storedRate).toBe("stored"));
    expect(result.current.formData.rate).toBe("1.085");
    expect(mockGetTransferRate).toHaveBeenLastCalledWith("acc-broker", "acc-usd", "2024-06-15");

    act(() => result.current.handleChange("amount", "1000"));
    await waitFor(() => expect(result.current.preview).not.toBeNull());
    expect(mockPreview.mock.lastCall?.[0].exchange_rate).toBeNull();

    act(() => result.current.handleChange("rate", "1.1"));
    await waitFor(() => expect(mockPreview.mock.lastCall?.[0].exchange_rate).toBe(1_100_000));
    expect(result.current.storedRate).toBe("typed");
    const reads = mockGetTransferRate.mock.calls.length;
    act(() => result.current.handleChange("date", "2024-06-10"));
    expect(mockGetTransferRate.mock.calls.length).toBe(reads);
  });

  // TRF-072 — with no rate stored, or a read that failed, the field stays empty; no rate is
  // sent and the core says none is stored.
  it.each([
    ["none stored", () => Promise.resolve(ok(null))],
    ["an error", () => Promise.resolve({ status: "error", error: { code: "DatabaseError" } })],
    ["a thrown read", () => Promise.reject(new Error("offline"))],
  ])("leaves the missing rate to the core after %s", async (_case, read) => {
    mockGetTransferRate.mockImplementation(read);
    mockPreview.mockResolvedValue({
      status: "error",
      error: { code: "TransferRateMissing", from_currency: "EUR", to_currency: "USD" },
    });
    const { result } = setup();
    act(() => result.current.handleChange("toAccountId", "acc-usd"));
    act(() => result.current.handleChange("amount", "1000"));
    await waitFor(() => expect(result.current.storedRate).toBe("none"));
    expect(result.current.formData.rate).toBe("");
    await waitFor(() => expect(result.current.error?.key).toBe("cash_transfer.error_rate_missing"));
    expect(mockPreview.mock.lastCall?.[0].exchange_rate).toBeNull();
    expect(result.current.isFormValid).toBe(false);
  });

  // A rate typed for one account is not another's: a new account reads the stored rate again.
  it("reads the stored rate again when the receiving account changes", async () => {
    mockGetTransferRate.mockResolvedValue(ok(1_085_000));
    const { result } = setup();
    act(() => result.current.handleChange("toAccountId", "acc-usd"));
    await waitFor(() => expect(result.current.storedRate).toBe("stored"));
    act(() => result.current.handleChange("rate", "1.2"));
    expect(result.current.storedRate).toBe("typed");

    act(() => result.current.handleChange("toAccountId", "acc-savings"));
    expect(result.current.formData.rate).toBe("");
    const reads = mockGetTransferRate.mock.calls.length;
    act(() => result.current.handleChange("toAccountId", "acc-usd"));
    await waitFor(() => expect(result.current.storedRate).toBe("stored"));
    expect(mockGetTransferRate.mock.calls.length).toBe(reads + 1);
    expect(result.current.formData.rate).toBe("1.085");
  });

  // F32 — the form judges no day and no sign: the core's refusal of either is shown.
  it.each([
    ["a day in the future", "date", "2999-01-01", "DateInFuture"],
    ["a negative amount", "amount", "-5", "AmountNotPositive"],
  ] as const)("sends %s and shows the core's refusal", async (_case, field, value, code) => {
    mockPreview.mockResolvedValue({ status: "error", error: { code } });
    const { result } = setup();
    act(() => result.current.handleChange("toAccountId", "acc-savings"));
    act(() => result.current.handleChange("amount", "10"));
    act(() => result.current.handleChange(field, value));
    await waitFor(() => expect(result.current.error?.key).toBe(`error.${code}`));
    const sent = mockPreview.mock.lastCall?.[0];
    expect(field === "date" ? sent.date : sent.amount_micros).toBe(
      field === "date" ? value : -5_000_000,
    );
    expect(result.current.isFormValid).toBe(false);
  });

  // #1200 / TRF-071 — an amount past the cash line's limit is stated under the amount, as an
  // amount.
  it("states an amount too large under the amount (#1200)", async () => {
    mockPreview.mockResolvedValue({ status: "error", error: { code: "QuantityOutOfRange" } });
    const { result } = setup();
    act(() => result.current.handleChange("toAccountId", "acc-savings"));
    act(() => result.current.handleChange("amount", "9999999999999"));
    await waitFor(() =>
      expect(result.current.amountError).toEqual({ key: "cash_transfer.error_amount_too_large" }),
    );
    expect(result.current.error).toBeNull();
    expect(result.current.isFormValid).toBe(false);
  });

  // TRF-072B — the core's refusal is shown and the save stays closed; a preview that threw
  // shows the generic message.
  it("shows what the core refuses and keeps the save closed", async () => {
    mockPreview.mockResolvedValue({
      status: "error",
      error: { code: "InsufficientCash", current_balance_micros: 4_250_000_000, currency: "EUR" },
    });
    const { result } = setup();
    act(() => result.current.handleChange("toAccountId", "acc-savings"));
    act(() => result.current.handleChange("amount", "5000"));
    await waitFor(() => expect(result.current.error?.key).toBe("cash.insufficient_cash_inline"));
    expect(result.current.error?.vars?.currency).toBe("EUR");
    expect(result.current.isFormValid).toBe(false);
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(mockRecord).not.toHaveBeenCalled();

    mockPreview.mockRejectedValue(new Error("offline"));
    act(() => result.current.handleChange("amount", "10"));
    await waitFor(() => expect(result.current.error?.key).toBe("error.Unknown"));
  });

  // TRF-072 — the save sends the transfer as previewed, with its note; the date is kept for
  // the next operation.
  it("records the transfer with its note and says so", async () => {
    mockPreview.mockResolvedValue(
      ok({ amount_received_micros: 250_000_000, exchange_rate: 1_000_000 }),
    );
    mockRecord.mockResolvedValue(ok([]));
    const { result } = setup();
    act(() => result.current.handleChange("date", "2024-06-15"));
    act(() => result.current.handleChange("toAccountId", "acc-savings"));
    act(() => result.current.handleChange("amount", "250"));
    act(() => result.current.handleChange("note", "to the savings"));
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(mockRecord).toHaveBeenCalledWith({
      from_account_id: "acc-broker",
      to_account_id: "acc-savings",
      date: "2024-06-15",
      amount_micros: 250_000_000,
      exchange_rate: null,
      note: "to the savings",
    });
    expect(mockShowSnackbar).toHaveBeenCalledWith("transfer.recorded", "success");
    expect(onSubmitSuccess).toHaveBeenCalled();
    expect(localStorage.getItem("last_operation_date_acc-broker")).toBe("2024-06-15");
  });

  // TRF-072 — a refusal on save is shown and holds until a figure changes.
  it("shows a refusal on save until a figure changes", async () => {
    mockPreview.mockResolvedValue(
      ok({ amount_received_micros: 250_000_000, exchange_rate: 1_000_000 }),
    );
    mockRecord.mockResolvedValue({ status: "error", error: { code: "TransferToSameAccount" } });
    const { result } = setup();
    act(() => result.current.handleChange("toAccountId", "acc-savings"));
    act(() => result.current.handleChange("amount", "250"));
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(result.current.error?.key).toBe("cash_transfer.error_same_account");
    expect(onSubmitSuccess).not.toHaveBeenCalled();
    act(() => result.current.handleChange("note", "kept"));
    expect(result.current.error).not.toBeNull();
    act(() => result.current.handleChange("amount", "251"));
    expect(result.current.error).toBeNull();
  });

  // TRF-074 / TRF-072B — a correction is previewed and saved as a correction, its filled
  // rate sent as typed; no stored rate is read.
  it("previews and saves a correction with its filled rate", async () => {
    mockPreviewCorrection.mockResolvedValue(
      ok({ amount_received_micros: 1_085_000_000, exchange_rate: 1_085_000 }),
    );
    mockCorrect.mockResolvedValue(ok([]));
    const { result } = setup(editMode);
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    const figures = {
      transfer_id: "trf-1",
      date: "2024-06-15",
      amount_micros: 1_000_000_000,
      exchange_rate: 1_085_000,
    };
    expect(mockPreviewCorrection).toHaveBeenCalledWith({ ...figures, note: null });
    expect(mockGetTransferRate).not.toHaveBeenCalled();
    expect(mockPreview).not.toHaveBeenCalled();

    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(mockCorrect).toHaveBeenCalledWith({ ...figures, note: null });
    expect(mockRecord).not.toHaveBeenCalled();
    expect(onSubmitSuccess).toHaveBeenCalled();
    expect(localStorage.length).toBe(0);
  });
});
