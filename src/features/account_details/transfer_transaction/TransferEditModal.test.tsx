import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAppStore } from "@/lib/store";
import { TransferEditModal } from "./TransferEditModal";

const { mockGetTransfer, mockGetAccountDetails, mockShowSnackbar } = vi.hoisted(() => ({
  mockGetTransfer: vi.fn(),
  mockGetAccountDetails: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    getTransfer: mockGetTransfer,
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

// Stub the form; surface the target, the accounts and the edit context it is given.
vi.mock("./TransferModal", () => ({
  TransferModal: ({
    accountId,
    target,
    destinations,
    editMode,
  }: {
    accountId: string;
    target: { heldQuantity: string; averagePriceMicro: number; accountCurrency: string };
    destinations: { id: string }[];
    editMode: { toAccountId: string; initialRate: string; initialSentQuantity: string };
  }) => (
    <div data-testid="transfer-form">
      {accountId}:{target.heldQuantity}:{target.averagePriceMicro}:{target.accountCurrency}:
      {destinations.map((d) => d.id).join(",")}:{editMode.toAccountId}:{editMode.initialRate}:
      {editMode.initialSentQuantity}
    </div>
  ),
}));

// Stub the cash form likewise.
vi.mock("../cash_transfer_transaction/CashTransferModal", () => ({
  CashTransferModal: ({
    accountId,
    target,
    destinations,
    editMode,
  }: {
    accountId: string;
    target: { heldCash: string; accountName: string; accountCurrency: string };
    destinations: { id: string }[];
    editMode: {
      transferId: string;
      toAccountId: string;
      initialAmount: string;
      initialRate: string;
    };
  }) => (
    <div data-testid="cash-transfer-form">
      {accountId}:{target.heldCash}:{target.accountName}:{target.accountCurrency}:
      {destinations.map((d) => d.id).join(",")}:{editMode.transferId}:{editMode.toAccountId}:
      {editMode.initialAmount}:{editMode.initialRate}
    </div>
  ),
}));

// 0.2 BTC sent at a cost of 4,000: its average price is 20,000.
const transfer = {
  transfer_id: "trf-1",
  from_account_id: "acc-exchange",
  to_account_id: "acc-usd",
  asset_id: "asset-btc",
  date: "2024-06-15",
  quantity_sent: "0.2",
  quantity_received: "0.19",
  cost: 4_000_000_000,
  exchange_rate: 1_080_000,
  note: null,
};

const props = { transferId: "trf-1", onClose: vi.fn(), onSubmitSuccess: vi.fn() };

describe("TransferEditModal (TRF-057)", () => {
  beforeEach(() => {
    mockGetTransfer.mockReset();
    mockGetAccountDetails.mockReset();
    mockShowSnackbar.mockReset();
    props.onClose.mockReset();
    useAppStore.setState({
      assets: [{ id: "asset-btc", name: "Bitcoin", reference: "BTC" }] as never,
      accounts: [
        { id: "acc-exchange", name: "Exchange", currency: "EUR" },
        { id: "acc-usd", name: "Broker", currency: "USD" },
      ] as never,
    } as never);
  });

  // TRF-057 — the form for the whole transfer: sent from its own account, at its own average
  // price, with what is held today and its other accounts.
  it("opens the form for the whole transfer from its sending account", async () => {
    mockGetTransfer.mockResolvedValue({ status: "ok", data: transfer });
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: { holdings: [{ asset_id: "asset-btc", quantity: "0.3" }] },
    });
    render(<TransferEditModal {...props} />);
    await waitFor(() => expect(screen.getByTestId("transfer-form")).toBeInTheDocument());
    expect(mockGetAccountDetails).toHaveBeenCalledWith("acc-exchange");
    expect(screen.getByTestId("transfer-form").textContent).toBe(
      "acc-exchange:0.3:21052631578:EUR:acc-usd:acc-usd:1.080:0.2",
    );
  });

  // TRF-074 — a cash transfer opens the cash form, with the cash its sending account holds
  // today, its amount and its rate.
  it("opens the cash form for a cash transfer", async () => {
    mockGetTransfer.mockResolvedValue({
      status: "ok",
      data: { ...transfer, asset_id: "system-cash-eur", quantity_sent: "1000", cost: 0 },
    });
    mockGetAccountDetails.mockResolvedValue({
      status: "ok",
      data: { holdings: [{ asset_id: "system-cash-eur", quantity: "3250" }] },
    });
    render(<TransferEditModal {...props} />);
    await waitFor(() => expect(screen.getByTestId("cash-transfer-form")).toBeInTheDocument());
    expect(screen.getByTestId("cash-transfer-form").textContent).toBe(
      "acc-exchange:3250:Exchange:EUR:acc-usd:trf-1:acc-usd:1000.000:1.080",
    );
    expect(screen.queryByTestId("transfer-form")).toBeNull();
  });

  // TRF-057 — nothing held once the transfer took it all.
  it("reads nothing held once the transfer moved it all", async () => {
    mockGetTransfer.mockResolvedValue({ status: "ok", data: transfer });
    mockGetAccountDetails.mockResolvedValue({ status: "ok", data: { holdings: [] } });
    render(<TransferEditModal {...props} />);
    await waitFor(() =>
      expect(screen.getByTestId("transfer-form").textContent).toMatch(/^acc-exchange:0:/),
    );
  });

  // TRF-060 — a transfer no longer whole: its message, and the form closes.
  it("says so and closes when the transfer is not read", async () => {
    mockGetTransfer.mockResolvedValue({ status: "error", error: { code: "TransferNotFound" } });
    render(<TransferEditModal {...props} />);
    await waitFor(() =>
      expect(mockShowSnackbar).toHaveBeenCalledWith("transfer.error_TransferNotFound", "error"),
    );
    expect(props.onClose).toHaveBeenCalled();
    expect(screen.queryByTestId("transfer-form")).toBeNull();
  });

  // A failed read of the holding: its message, and the form closes.
  it("says so and closes when the holding is not read", async () => {
    mockGetTransfer.mockResolvedValue({ status: "ok", data: transfer });
    mockGetAccountDetails.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });
    render(<TransferEditModal {...props} />);
    await waitFor(() =>
      expect(mockShowSnackbar).toHaveBeenCalledWith("error.DatabaseError", "error"),
    );
    expect(props.onClose).toHaveBeenCalled();
  });
});
