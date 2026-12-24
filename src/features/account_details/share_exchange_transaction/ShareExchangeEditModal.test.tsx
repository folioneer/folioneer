import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAppStore } from "@/lib/store";
import { ShareExchangeEditModal } from "./ShareExchangeEditModal";

const { mockGetShareExchange, mockGetAccountDetails, mockShowSnackbar } = vi.hoisted(() => ({
  mockGetShareExchange: vi.fn(),
  mockGetAccountDetails: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    getShareExchange: mockGetShareExchange,
    getAccountDetails: mockGetAccountDetails,
  },
}));

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));

vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn() } }));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

// Stub the form; surface the target, what it can receive and the edit context it is given.
vi.mock("./ShareExchangeModal", () => ({
  ShareExchangeModal: ({
    accountId,
    target,
    receivable,
    editMode,
  }: {
    accountId: string;
    target: { heldQuantity: string; averagePriceMicro: number | null; assetCurrency: string };
    receivable: { id: string }[];
    editMode: { initialGiven: string; initialCash: string; initialValue: string };
  }) => (
    <div data-testid="share-exchange-form">
      {accountId}:{target.heldQuantity}:{target.averagePriceMicro ?? "none"}:{target.assetCurrency}:
      {receivable.map((a) => a.id).join(",")}:{editMode.initialGiven}:{editMode.initialCash}:
      {editMode.initialValue}
    </div>
  ),
}));

// 120 ALP given up at a cost of 5,424: their average price is 45.20.
const exchange = {
  share_exchange_id: "shx-1",
  account_id: "acc-1",
  asset_given_id: "asset-alp",
  asset_received_id: "asset-bet",
  date: "2026-06-15",
  quantity_given: "120",
  quantity_received: "180",
  cost_given: 5_424_000_000,
  cost_received: 5_203_740_000,
  cash_paid: 240_000_000,
  cash_rate: 1_000_000,
  cash_credited: 240_000_000,
  cash_share: 220_260_000,
  cash_realized: 19_740_000,
  value_received: null,
  spin_off_percentage: null,
  operation_group_id: null,
  value_rate: 1_000_000,
  spin_off: false,
  note: null,
};

const props = { shareExchangeId: "shx-1", onClose: vi.fn(), onSubmitSuccess: vi.fn() };

describe("ShareExchangeEditModal (SHX-030)", () => {
  beforeEach(() => {
    mockGetShareExchange.mockReset();
    mockGetAccountDetails.mockReset();
    mockShowSnackbar.mockReset();
    props.onClose.mockReset();
    useAppStore.setState({
      assets: [
        { id: "asset-alp", name: "Alpha", reference: "ALP", currency: "EUR" },
        { id: "asset-bet", name: "Beta", reference: "BET", currency: "EUR" },
      ] as never,
      accounts: [{ id: "acc-1", name: "Broker", currency: "EUR" }] as never,
    } as never);
  });

  // SHX-030 — the form for the whole exchange, filled from it, its asset received locked.
  it("opens the form for the whole exchange, filled from it", async () => {
    mockGetShareExchange.mockResolvedValue({ status: "ok", data: exchange });
    mockGetAccountDetails.mockResolvedValue({ status: "ok", data: { holdings: [] } });
    render(<ShareExchangeEditModal {...props} />);
    await waitFor(() => expect(screen.getByTestId("share-exchange-form")).toBeInTheDocument());
    expect(mockGetAccountDetails).toHaveBeenCalledWith("acc-1");
    expect(screen.getByTestId("share-exchange-form").textContent).toBe(
      "acc-1:0:45200000:EUR:asset-bet:120.000:240.000:",
    );
  });

  // SHX-030A, #1410 — a spin-off gives up no share: the form is given no average price.
  it("opens the form of a spin-off with no average price", async () => {
    const spinOff = { ...exchange, quantity_given: "0", cash_paid: null, spin_off: true };
    mockGetShareExchange.mockResolvedValue({ status: "ok", data: spinOff });
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: { holdings: [{ asset_id: "asset-alp", quantity: "120" }] },
    });
    render(<ShareExchangeEditModal {...props} />);
    const form = await screen.findByTestId("share-exchange-form");
    expect(form.textContent).toContain("acc-1:120:none:EUR:asset-bet:");
  });

  // SHX-050 — an exchange no longer whole: its message, and the form closes.
  it("says so and closes when the exchange is not read", async () => {
    mockGetShareExchange.mockResolvedValue({
      status: "error",
      error: { code: "ShareExchangeNotFound" },
    });
    render(<ShareExchangeEditModal {...props} />);
    await waitFor(() =>
      expect(mockShowSnackbar).toHaveBeenCalledWith(
        "share_exchange.error_ShareExchangeNotFound",
        "error",
      ),
    );
    expect(props.onClose).toHaveBeenCalled();
  });

  it("says so and closes when the holding is not read", async () => {
    mockGetShareExchange.mockResolvedValue({ status: "ok", data: exchange });
    mockGetAccountDetails.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });
    render(<ShareExchangeEditModal {...props} />);
    await waitFor(() =>
      expect(mockShowSnackbar).toHaveBeenCalledWith("error.DatabaseError", "error"),
    );
    expect(props.onClose).toHaveBeenCalled();
  });
});
