import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { formatExactQuantity } from "@/lib/shownFigures";
import { useFractionTransaction } from "./useFractionTransaction";

const { mockOperations, mockPreview, mockRecord, mockShowSnackbar, mockSetLastDate } = vi.hoisted(
  () => ({
    mockOperations: vi.fn(),
    mockPreview: vi.fn(),
    mockRecord: vi.fn(),
    mockShowSnackbar: vi.fn(),
    mockSetLastDate: vi.fn(),
  }),
);

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    getFractionOperations: mockOperations,
    previewFraction: mockPreview,
    recordFraction: mockRecord,
  },
}));

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

vi.mock("@/lib/lastOperationDateStorage", () => ({
  getLastOperationDate: () => "2026-06-18",
  setLastOperationDate: mockSetLastDate,
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const fakeSubmit = { preventDefault: vi.fn() } as unknown as React.FormEvent;
const target = { assetId: "asset-1", assetName: "Acme Corp" };
const onSubmitSuccess = vi.fn();
const PROPS = { accountId: "account-1", target, onSubmitSuccess };

const split = { id: "op-1", transaction_type: "Split", date: "2026-06-12" };
const view = {
  quantity: "0.5",
  date: "2026-06-18",
  cash: 12_400_000,
  cost: 10_250_000,
  realized_pnl: 2_150_000,
  held_after: "39",
  brought_in: null,
};
const dto = (overrides: Record<string, unknown> = {}) => ({
  account_id: "account-1",
  asset_id: "asset-1",
  date: "2026-06-18",
  quantity: "0.5",
  cash: 12_400_000,
  operation_group_id: null,
  operation_id: null,
  note: null,
  ...overrides,
});

function typeFigures(result: { current: ReturnType<typeof useFractionTransaction> }) {
  act(() => result.current.handleChange("quantity", "0.5"));
  act(() => result.current.handleChange("cash", "12.40"));
}

describe("useFractionTransaction", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockOperations.mockResolvedValue({ status: "ok", data: [split] });
    mockPreview.mockResolvedValue({ status: "ok", data: view });
    mockRecord.mockResolvedValue({ status: "ok", data: { id: "tx-1" } });
  });

  // FRA-013A — the operations offered are the core's, for this holding.
  it("offers the operations the core lists for the holding", async () => {
    const { result } = renderHook(() => useFractionTransaction(PROPS));

    await waitFor(() => expect(result.current.operations).toEqual([split]));
    expect(mockOperations).toHaveBeenCalledWith("account-1", "asset-1");
    expect(result.current.formData.operationId).toBe("");
    expect(result.current.formData.paidOn).toBe("2026-06-18");
  });

  // The operations could not be read: it is said, and nothing is saved without them.
  it("states that the operations could not be read and blocks the save", async () => {
    mockOperations.mockResolvedValue({ status: "error", error: { code: "AccountNotFound" } });
    const { result } = renderHook(() => useFractionTransaction(PROPS));

    await waitFor(() => expect(result.current.error).toEqual({ key: "error.AccountNotFound" }));
    typeFigures(result);
    await waitFor(() => expect(result.current.preview).toEqual(view));
    expect(result.current.error).toEqual({ key: "error.AccountNotFound" });
    expect(result.current.isFormValid).toBe(false);
    await act(async () => result.current.handleSubmit(fakeSubmit));
    expect(mockRecord).not.toHaveBeenCalled();
  });

  it("states a failed read of the operations as an unknown error", async () => {
    mockOperations.mockRejectedValue(new Error("ipc down"));
    const { result } = renderHook(() => useFractionTransaction(PROPS));

    await waitFor(() => expect(result.current.error).toEqual({ key: "error.Unknown" }));
    expect(result.current.isFormValid).toBe(false);
  });

  // FRA-025A — the core previews the Fraction as typed; nothing is asked before the figures.
  it("previews the fraction once its figures are typed, with the operation chosen", async () => {
    const { result } = renderHook(() => useFractionTransaction(PROPS));
    expect(mockPreview).not.toHaveBeenCalled();
    expect(result.current.isFormValid).toBe(false);

    typeFigures(result);
    await waitFor(() => expect(result.current.preview).toEqual(view));
    expect(mockPreview).toHaveBeenLastCalledWith(dto());
    expect(result.current.isFormValid).toBe(true);

    act(() => result.current.handleChange("operationId", "op-1"));
    await waitFor(() =>
      expect(mockPreview).toHaveBeenLastCalledWith(dto({ operation_id: "op-1" })),
    );
  });

  // FRA-011 — the core's refusal is stated with what is held, and nothing can be saved.
  it("states the core's refusal of the preview and blocks the save", async () => {
    mockPreview.mockResolvedValue({
      status: "error",
      error: { code: "Oversell", available: "0.25", requested: "0.5" },
    });
    const { result } = renderHook(() => useFractionTransaction(PROPS));

    typeFigures(result);

    await waitFor(() =>
      expect(result.current.error).toEqual({
        key: "error.Oversell",
        vars: { available: formatExactQuantity("0.25"), requested: formatExactQuantity("0.5") },
      }),
    );
    expect(result.current.isFormValid).toBe(false);
    await act(async () => result.current.handleSubmit(fakeSubmit));
    expect(mockRecord).not.toHaveBeenCalled();
  });

  // FRA-013A — saving sends the fraction, its operation and its note; the form then closes.
  it("records the fraction with its operation and its note", async () => {
    const { result } = renderHook(() => useFractionTransaction(PROPS));
    typeFigures(result);
    act(() => result.current.handleChange("operationId", "op-1"));
    act(() => result.current.handleChange("note", "Paid late"));
    await waitFor(() => expect(result.current.isFormValid).toBe(true));

    await act(async () => result.current.handleSubmit(fakeSubmit));

    expect(mockRecord).toHaveBeenCalledWith(dto({ operation_id: "op-1", note: "Paid late" }));
    expect(mockShowSnackbar).toHaveBeenCalledWith("fraction.recorded", "success");
    expect(mockSetLastDate).toHaveBeenCalledWith("account-1", "2026-06-18");
    expect(onSubmitSuccess).toHaveBeenCalledTimes(1);
  });

  // FRA-013A — an operation removed meanwhile: the refusal is stated and the form stays.
  it("states a refusal of the save and keeps the form open", async () => {
    mockRecord.mockResolvedValue({
      status: "error",
      error: { code: "FractionOperationNotFound" },
    });
    const { result } = renderHook(() => useFractionTransaction(PROPS));
    typeFigures(result);
    await waitFor(() => expect(result.current.isFormValid).toBe(true));

    await act(async () => result.current.handleSubmit(fakeSubmit));

    expect(result.current.error).toEqual({ key: "error.FractionOperationNotFound" });
    expect(onSubmitSuccess).not.toHaveBeenCalled();
    expect(mockShowSnackbar).not.toHaveBeenCalled();
  });
});
