import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ShareExchangeView } from "@/bindings";
import {
  type ReceivableAsset,
  type ShareExchangeEditMode,
  type ShareExchangeTarget,
  useShareExchange,
} from "./useShareExchange";

const { mockRecord, mockCorrect, mockPreview, mockShowSnackbar } = vi.hoisted(() => ({
  mockRecord: vi.fn(),
  mockCorrect: vi.fn(),
  mockPreview: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    recordShareExchange: mockRecord,
    correctShareExchange: mockCorrect,
    previewShareExchange: mockPreview,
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

// 120 ALP held at an average of 45.20 EUR in an EUR account.
const target: ShareExchangeTarget = {
  assetId: "asset-alp",
  assetName: "Alpha Industries",
  assetReference: "ALP",
  assetCurrency: "EUR",
  heldQuantity: "120",
  averagePriceMicro: 45_200_000,
  accountName: "Broker A",
  accountCurrency: "EUR",
};

const receivable: ReceivableAsset[] = [
  { id: "asset-bet", name: "Beta Group", reference: "BET", currency: "EUR" },
  { id: "asset-usd", name: "Gamma Corp", reference: "GAM", currency: "USD" },
];

const view: ShareExchangeView = {
  share_exchange_id: "preview",
  account_id: "acc-1",
  asset_given_id: "asset-alp",
  asset_received_id: "asset-bet",
  date: "2026-06-15",
  quantity_given: "120",
  quantity_received: "180",
  cost_given: 5_424_000_000,
  cost_received: 5_424_000_000,
  cash_paid: null,
  cash_rate: null,
  cash_credited: null,
  cash_share: null,
  cash_realized: null,
  value_received: 31_500_000,
  spin_off_percentage: null,
  fraction: null,
  value_rate: 1_000_000,
  spin_off: false,
  note: null,
};

const editMode: ShareExchangeEditMode = {
  shareExchangeId: "shx-1",
  assetReceivedId: "asset-bet",
  initialDate: "2026-06-15",
  initialGiven: "120",
  initialReceived: "180",
  initialValue: "",
  initialValueRate: "",
  initialCash: "240",
  initialCashRate: "",
  initialGivenQuantity: "120",
  initialNote: "Merger",
  initialSpinOff: false,
  initialPercentage: "",
};

describe("useShareExchange (#521, window.md § share-exchange-form)", () => {
  const onSubmitSuccess = vi.fn();

  beforeEach(() => {
    mockRecord.mockReset();
    mockCorrect.mockReset();
    mockPreview.mockReset();
    mockShowSnackbar.mockReset();
    onSubmitSuccess.mockClear();
    localStorage.clear();
    mockPreview.mockResolvedValue({ status: "ok", data: view });
  });

  const setup = (edit?: ShareExchangeEditMode) =>
    renderHook(() =>
      useShareExchange({ accountId: "acc-1", target, receivable, onSubmitSuccess, editMode: edit }),
    );

  const fill = (result: ReturnType<typeof setup>["result"]) => {
    act(() => {
      result.current.handleChange("date", "2026-06-15");
      result.current.handleChange("assetReceivedId", "asset-bet");
      result.current.handleChange("received", "180");
    });
  };

  it("gives up the whole holding by default", () => {
    const { result } = setup();
    expect(result.current.formData.given).toBe("120");
  });

  // SHX-052 — the summary is the core's preview, asked once the figures stand; the value
  // left empty is sent as none, for the core to take the price of the date (SHX-011A).
  it("previews the exchange in the core once its figures stand", async () => {
    const { result } = setup();
    expect(mockPreview).not.toHaveBeenCalled();
    fill(result);
    await waitFor(() => expect(result.current.preview).toEqual(view));
    expect(mockPreview).toHaveBeenLastCalledWith({
      account_id: "acc-1",
      asset_given_id: "asset-alp",
      asset_received_id: "asset-bet",
      date: "2026-06-15",
      quantity_given: "120",
      quantity_received: "180",
      cash_paid: null,
      cash_rate: null,
      value_received: null,
      spin_off_percentage: null,
      fraction: null,
      value_rate: null,
      note: null,
      spin_off: false,
    });
    expect(result.current.isFormValid).toBe(true);
  });

  it("refuses above what is held under the quantity given up, with no preview", () => {
    const { result } = setup();
    fill(result);
    act(() => result.current.handleChange("given", "121"));
    expect(result.current.overHolding).toBe(true);
    expect(result.current.isFormValid).toBe(false);
  });

  it("shows the preview's refusal and keeps the form from recording", async () => {
    mockPreview.mockResolvedValue({
      status: "error",
      error: { code: "ShareExchangeValueMissing" },
    });
    const { result } = setup();
    fill(result);
    act(() => {
      result.current.handleChange("hasCash", true);
      result.current.handleChange("cash", "240");
    });
    await waitFor(() =>
      expect(result.current.refusal?.message.key).toBe(
        "share_exchange.error_ShareExchangeValueMissing",
      ),
    );
    expect(result.current.isFormValid).toBe(false);
  });

  // F32 — a cash paid in another currency with no rate is sent as typed; the core's refusal
  // (SHX-010) is the message.
  it("sends a cash paid without its rate and shows the core's refusal", async () => {
    mockPreview.mockResolvedValue({
      status: "error",
      error: { code: "ShareExchangeRateMissing", from_currency: "USD", to_currency: "EUR" },
    });
    const { result } = renderHook(() =>
      useShareExchange({
        accountId: "acc-1",
        target: { ...target, assetCurrency: "USD" },
        receivable,
        onSubmitSuccess,
      }),
    );
    fill(result);
    act(() => {
      result.current.handleChange("hasCash", true);
      result.current.handleChange("cash", "240");
    });
    expect(result.current.cashBetweenCurrencies).toBe(true);
    await waitFor(() =>
      expect(result.current.refusal?.message.key).toBe(
        "share_exchange.error_ShareExchangeRateMissing",
      ),
    );
    expect(mockPreview).toHaveBeenLastCalledWith(
      expect.objectContaining({ cash_paid: 240_000_000, cash_rate: null }),
    );
    expect(result.current.isFormValid).toBe(false);
  });

  it("records the exchange and closes the form", async () => {
    mockRecord.mockResolvedValue({ status: "ok", data: [] });
    const { result } = setup();
    fill(result);
    act(() => {
      result.current.handleChange("value", "31.5");
      result.current.handleChange("note", "Merger");
    });
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(mockRecord).toHaveBeenCalledWith(
      expect.objectContaining({ value_received: 31_500_000, note: "Merger" }),
    );
    expect(mockShowSnackbar).toHaveBeenCalledWith("share_exchange.recorded", "success");
    expect(onSubmitSuccess).toHaveBeenCalled();
  });

  it("shows a refused recording and stays open", async () => {
    mockRecord.mockResolvedValue({ status: "error", error: { code: "ShareExchangeSameAsset" } });
    const { result } = setup();
    fill(result);
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(result.current.refusal?.message.key).toBe("share_exchange.error_ShareExchangeSameAsset");
    expect(onSubmitSuccess).not.toHaveBeenCalled();
  });

  // CSH-081 — a correction refused for lack of cash keeps what was typed and can be sent again.
  it("a refused correction can be sent again", async () => {
    mockCorrect.mockResolvedValue({
      status: "error",
      error: { code: "InsufficientCash", current_balance_micros: 0, currency: "EUR" },
    });
    const { result } = setup(editMode);
    const typed = result.current.formData;
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(result.current.refusal).not.toBeNull();
    expect(result.current.formData).toEqual(typed);
    expect(result.current.isFormValid).toBe(true);
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(mockCorrect).toHaveBeenCalledTimes(2);
  });

  // SHX-030 / SHX-011A — a moved date reads the new date's price unless a value was typed.
  it("lets a correction's moved date read the new date's price", () => {
    const filled = { ...editMode, initialValue: "31.500", initialValueRate: "1.000" };
    const { result } = setup(filled);
    act(() => result.current.handleChange("date", "2026-06-16"));
    expect(result.current.formData.value).toBe("");
    const typed = setup(filled).result;
    act(() => typed.current.handleChange("value", "32"));
    act(() => typed.current.handleChange("date", "2026-06-16"));
    expect(typed.current.formData.value).toBe("32");
  });

  // SHX-010B — a percentage typed that is no figure says so under its field.
  it("says when a spin-off's percentage is no figure", () => {
    const { result } = setup();
    act(() => {
      result.current.handleChange("spinOff", true);
      result.current.handleChange("percentage", "abc");
    });
    expect(result.current.percentageUnreadable).toBe(true);
    act(() => result.current.handleChange("percentage", "12.5"));
    expect(result.current.percentageUnreadable).toBe(false);
  });

  // SHX-010B / #524 — a spin-off gives up nothing and has no cash part: it sends its
  // percentage, in millionths of a percent.
  it("records a spin-off with its percentage, no quantity given and no cash", async () => {
    mockRecord.mockResolvedValue({ status: "ok", data: [] });
    const { result } = setup();
    fill(result);
    act(() => {
      result.current.handleChange("spinOff", true);
      result.current.handleChange("given", "999");
      result.current.handleChange("hasCash", true);
      result.current.handleChange("cash", "240");
      result.current.handleChange("percentage", "12.5");
    });
    expect(result.current.overHolding).toBe(false);
    await waitFor(() => expect(result.current.isFormValid).toBe(true));
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(mockShowSnackbar).toHaveBeenCalledWith("share_exchange.recorded_spin_off", "success");
    expect(mockRecord).toHaveBeenCalledWith(
      expect.objectContaining({
        spin_off: true,
        spin_off_percentage: 12_500_000,
        fraction: null,
        quantity_given: "",
        cash_paid: null,
      }),
    );
  });

  // SHX-030A / SHX-030B — a spin-off is corrected as one, its kind kept, its percentage
  // changed or removed.
  it("corrects a spin-off with its kind and a removed percentage", async () => {
    mockCorrect.mockResolvedValue({ status: "ok", data: [] });
    const { result } = setup({
      ...editMode,
      initialGiven: "0",
      initialCash: "",
      initialSpinOff: true,
      initialPercentage: "12.500",
    });
    expect(result.current.formData.spinOff).toBe(true);
    act(() => result.current.handleChange("percentage", ""));
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(mockCorrect).toHaveBeenCalledWith(
      expect.objectContaining({ spin_off: true, spin_off_percentage: null, quantity_given: "" }),
    );
  });

  // SHX-010B / F32 — a percentage out of bounds is sent for the core to refuse.
  it("sends a spin-off's percentage as typed for the core to judge", async () => {
    const { result } = setup();
    fill(result);
    act(() => {
      result.current.handleChange("spinOff", true);
      result.current.handleChange("percentage", "0");
    });
    await waitFor(() =>
      expect(mockPreview).toHaveBeenLastCalledWith(
        expect.objectContaining({ spin_off: true, spin_off_percentage: 0 }),
      ),
    );
  });

  // SHX-030 — a correction is filled from the exchange, counts its given side back into what
  // is held, is not previewed, and is sent as one.
  it("corrects the exchange as one, without a preview", async () => {
    mockCorrect.mockResolvedValue({ status: "ok", data: [] });
    const { result } = setup(editMode);
    expect(result.current.formData.hasCash).toBe(true);
    expect(result.current.heldQuantity).toBe("240");
    act(() => result.current.handleChange("received", "200"));
    await act(() => result.current.handleSubmit(fakeSubmit));
    expect(mockPreview).not.toHaveBeenCalled();
    expect(mockCorrect).toHaveBeenCalledWith({
      share_exchange_id: "shx-1",
      date: "2026-06-15",
      quantity_given: "120",
      quantity_received: "200",
      cash_paid: 240_000_000,
      cash_rate: null,
      value_received: null,
      spin_off_percentage: null,
      value_rate: null,
      note: "Merger",
      spin_off: false,
    });
    expect(mockShowSnackbar).toHaveBeenCalledWith("share_exchange.corrected", "success");
  });
});
