import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ShareExchangeModal } from "./ShareExchangeModal";

const { mockPreview, mockRecord, mockGetNonCashAssets, mockOpenCreation } = vi.hoisted(() => ({
  mockPreview: vi.fn(),
  mockRecord: vi.fn(),
  mockGetNonCashAssets: vi.fn(),
  mockOpenCreation: vi.fn(),
}));

vi.mock("@/lib/assetCreationRequest", () => ({
  useAssetCreationRequest: (select: (s: { open: unknown }) => unknown) =>
    select({ open: mockOpenCreation }),
}));

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    previewShareExchange: mockPreview,
    recordShareExchange: mockRecord,
    correctShareExchange: vi.fn(),
    getNonCashAssets: mockGetNonCashAssets,
    subscribeToEvents: vi.fn(() => Promise.resolve(() => {})),
  },
}));

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({ useSnackbar: () => vi.fn() }));
vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn() } }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const target = {
  assetId: "asset-alp",
  assetName: "Alpha Industries",
  assetReference: "ALP",
  assetCurrency: "USD",
  heldQuantity: "120",
  averagePriceMicro: 45_200_000,
  accountName: "Broker A",
  accountCurrency: "EUR",
};

const view = {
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
  operation_group_id: null,
  value_rate: 1_000_000,
  spin_off: false,
  note: null,
};

const props = {
  isOpen: true,
  onClose: vi.fn(),
  accountId: "acc-1",
  target,
  onSubmitSuccess: vi.fn(),
};

const editMode = {
  shareExchangeId: "shx-1",
  assetReceivedId: "asset-bet",
  initialDate: "2026-06-15",
  initialGiven: "120",
  initialReceived: "180",
  initialValue: "",
  initialValueRate: "",
  initialCash: "",
  initialCashRate: "",
  initialGivenQuantity: "120",
  initialNote: "",
  initialSpinOff: false,
  initialPercentage: "",
};

// #521 (window.md § share-exchange-form) — the form of the validated mocks.
describe("ShareExchangeModal (#521)", () => {
  beforeEach(() => {
    mockPreview.mockReset();
    mockPreview.mockResolvedValue({ status: "ok", data: view });
    mockGetNonCashAssets.mockResolvedValue({
      status: "ok",
      data: [{ id: "asset-bet", name: "Beta Group", reference: "BET", currency: "USD" }],
    });
  });

  it("shows the core's summary and the price an empty value takes", async () => {
    render(
      <ShareExchangeModal
        {...props}
        receivable={[{ id: "asset-bet", name: "Beta Group", reference: "BET", currency: "USD" }]}
        editMode={editMode}
      />,
    );
    expect(screen.getByText("share_exchange.edit_title")).toBeInTheDocument();
    // A correction is not previewed (SHX-052): no summary, no hint.
    expect(document.querySelector("#share-exchange-summary")).toBeNull();
    expect(mockPreview).not.toHaveBeenCalled();
    // Between currencies the value carries its rate field.
    expect(document.querySelector("#share-exchange-value-rate")).not.toBeNull();
  });

  it("opens the cash fields, with the rate the asset's currency needs", () => {
    render(<ShareExchangeModal {...props} />);
    expect(screen.getByText("share_exchange.modal_title")).toBeInTheDocument();
    expect(document.querySelector("#share-exchange-cash")).toBeNull();
    fireEvent.click(document.querySelector("#share-exchange-has-cash") as Element);
    expect(document.querySelector("#share-exchange-cash")).not.toBeNull();
    expect(document.querySelector("#share-exchange-cash-rate")).not.toBeNull();
  });

  it("says when the quantity given up is above what is held", () => {
    render(<ShareExchangeModal {...props} />);
    fireEvent.change(document.querySelector("#share-exchange-given") as Element, {
      target: { value: "121" },
    });
    fireEvent.blur(document.querySelector("#share-exchange-given") as Element);
    expect(screen.getByText("transfer.error_over_holding")).toBeInTheDocument();
  });

  it("shows the summary of the preview once the figures stand", async () => {
    const user = userEvent.setup();
    render(<ShareExchangeModal {...props} />);
    await user.type(document.querySelector("#share-exchange-asset-received") as Element, "s");
    await user.click(await screen.findByRole("option", { name: "share_exchange.asset_option" }));
    await user.type(document.querySelector("#share-exchange-received") as Element, "180");
    await user.tab();
    await waitFor(() =>
      expect(document.querySelector("#share-exchange-summary")?.textContent).toBe(
        "share_exchange.summary_moved_nothing_realized",
      ),
    );
    expect(document.querySelector("#share-exchange-value-hint")?.textContent).toBe(
      "share_exchange.value_default",
    );
  });

  // #524 — a spin-off asks the percentage, not the quantity given up nor a cash part.
  it("asks a spin-off's percentage in place of the quantity given and the cash", () => {
    render(<ShareExchangeModal {...props} />);
    fireEvent.click(document.querySelector("#share-exchange-kind-spin-off") as Element);
    expect(document.querySelector("#share-exchange-percentage")).not.toBeNull();
    expect(document.querySelector("#share-exchange-given")).toBeNull();
    expect(document.querySelector("#share-exchange-has-cash")).toBeNull();
    expect(screen.getByText("share_exchange.action_record_spin_off")).toBeInTheDocument();
  });

  // SHX-012A — a spin-off's refusal for lack of units shows below the form: it has no
  // quantity given to sit under.
  it("shows a spin-off's refusal for lack of units below the form", async () => {
    mockPreview.mockResolvedValue({ status: "error", error: { code: "ClosedPosition" } });
    const user = userEvent.setup();
    render(<ShareExchangeModal {...props} />);
    await user.click(document.querySelector("#share-exchange-kind-spin-off") as Element);
    await user.type(document.querySelector("#share-exchange-asset-received") as Element, "s");
    await user.click(await screen.findByRole("option", { name: "share_exchange.asset_option" }));
    await user.type(document.querySelector("#share-exchange-received") as Element, "40");
    await user.tab();
    await waitFor(() =>
      expect(document.querySelector("#share-exchange-error")?.textContent).toBe(
        "transaction.error_none_held_on",
      ),
    );
  });

  // F31 — an asset received not created yet: the shell's asset form, which hands back its id.
  it("asks the shell's asset form to create an asset received", async () => {
    const user = userEvent.setup();
    render(<ShareExchangeModal {...props} />);
    await user.type(document.querySelector("#share-exchange-asset-received") as Element, "Newco");
    await user.click(await screen.findByRole("option", { name: /asset.create_new/ }));
    expect(mockOpenCreation).toHaveBeenCalledWith(
      expect.objectContaining({ prefill: expect.objectContaining({ name: "Newco" }) }),
    );
  });
});
