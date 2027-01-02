import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Account } from "@/bindings";
import { useAppStore } from "@/lib/store";
import { DeleteTransactionDialog } from "./DeleteTransactionDialog";
import type { TransactionRowViewModel } from "./presenter";

const { mockCancel, mockRemove, mockShowSnackbar } = vi.hoisted(() => ({
  mockCancel: vi.fn(),
  mockRemove: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("../useTransactions", () => ({
  useTransactions: () => ({ cancelTransaction: mockCancel, removeOperationGroup: mockRemove }),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, string>) =>
      vars ? `${key} ${JSON.stringify(vars)}` : key,
    i18n: { language: "en-US" },
  }),
}));

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));

const row = (over: Partial<TransactionRowViewModel> = {}): TransactionRowViewModel => ({
  id: "fraction-1",
  accountId: "acc-1",
  assetId: "dlt",
  assetName: "Delta Chemicals",
  accountName: "Main",
  type: "Fraction",
  transferAccount: null,
  date: "2026-06-19",
  quantity: "0.400",
  exactQuantity: null,
  unitPrice: "45.500",
  exchangeRate: "1.000",
  fees: "0.000",
  totalAmount: "18.200",
  note: null,
  realizedPnl: "0.020",
  realizedPnlRaw: 20_000,
  ...over,
});

const operation = {
  groupId: "g-1",
  lines: 2,
  type: "FreeShares",
  assetName: "Delta Chemicals",
  date: "2026-06-15",
  spinOff: false,
};

function renderDialog(deleting: TransactionRowViewModel) {
  const onClose = vi.fn();
  const onDeleted = vi.fn();
  render(
    <DeleteTransactionDialog
      row={deleting}
      accountId="acc-1"
      confirmId="journal-delete-confirm"
      onClose={onClose}
      onDeleted={onDeleted}
    />,
  );
  return { onClose, onDeleted };
}

// #1602 (the validated mock) — the question says which transaction: its kind and its asset, then
// its date and its figures.
describe("DeleteTransactionDialog — the transaction named (#1602)", () => {
  const before = useAppStore.getState();
  beforeEach(() => {
    useAppStore.setState({ accounts: [{ id: "acc-1", currency: "EUR" } as Account] });
  });
  afterEach(() => {
    useAppStore.setState(before);
  });

  const transfer = { transferAccount: { id: "b", name: "Broker B" } };
  const exchange = { shareExchangeAsset: { id: "glx", name: "Globex Inc" } };
  const spinOff = { ...exchange, shareExchangeSpinOff: true };
  const money = { quantity: null, amount: "1,500.00" };
  const moved = { quantity: "10", exactQuantity: null, amount: "1,000.00" };
  const to = (way: string, name: string) => `transaction.delete_named_${way} {"name":"${name}"}`;

  it.each([
    ["a purchase", "Purchase", {}, money, "", "1,500.00 EUR"],
    ["a split, with no amount", "Split", {}, { quantity: null, amount: null }, "", ""],
    ["a transfer out", "TransferOut", transfer, moved, to("to", "Broker B"), "10 · 1,000.00 EUR"],
    ["a transfer in", "TransferIn", transfer, moved, to("from", "Broker B"), "10 · 1,000.00 EUR"],
    [
      "an exchange",
      "ShareExchangeGiven",
      exchange,
      moved,
      to("for", "Globex Inc"),
      "10 · 1,000.00 EUR",
    ],
    [
      "a spin-off's cost",
      "ShareExchangeGiven",
      spinOff,
      moved,
      to("to", "Globex Inc"),
      "1,000.00 EUR",
    ],
    [
      "a spin-off's shares",
      "ShareExchangeReceived",
      spinOff,
      moved,
      to("from", "Globex Inc"),
      "10 · 1,000.00 EUR",
    ],
  ])("#1602 names %s", (_, type, over, deletedFigures, other, figures) => {
    renderDialog(row({ type, ...over, deletedFigures }));
    const line = (of: string) =>
      document.getElementById(`journal-delete-confirm-subject-${of}`)?.textContent;
    const kind =
      type.startsWith("Share") && "shareExchangeSpinOff" in over
        ? type.replace("ShareExchange", "SpinOff")
        : type;
    expect(line("name")).toBe(
      [`transaction.type_${kind.toLowerCase()}`, "Delta Chemicals", other]
        .filter(Boolean)
        .join(" · "),
    );
    expect(line("details")).toBe(["6/19/2026", figures].filter(Boolean).join(" · "));
  });
});

describe("DeleteTransactionDialog (TXL-040, FRA-041, FRA-052)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockCancel.mockResolvedValue({ error: null });
    mockRemove.mockResolvedValue({ error: null });
  });

  it("deletes a line alone with one confirmation", async () => {
    const { onDeleted } = renderDialog(row({ operation: null }));
    expect(screen.queryByTestId("journal-delete-confirm-secondary")).toBeNull();
    fireEvent.click(screen.getByTestId("journal-delete-confirm"));
    await waitFor(() => expect(mockCancel).toHaveBeenCalledWith("fraction-1", "acc-1"));
    expect(mockRemove).not.toHaveBeenCalled();
    await waitFor(() => expect(onDeleted).toHaveBeenCalled());
  });

  it("names a line's operation and deletes it whole, or the line alone", async () => {
    renderDialog(row({ operation }));
    const message = screen.getByText(/transaction.delete_operation_message/);
    expect(message.textContent).toContain('"lines":"2"');
    expect(message.textContent).toContain('"asset":"Delta Chemicals"');
    expect(message.textContent).toContain('"operation":"transaction.type_freeshares"');
    expect(message.textContent).toContain('"date":"6/15/2026"');

    fireEvent.click(screen.getByTestId("journal-delete-confirm"));
    await waitFor(() => expect(mockRemove).toHaveBeenCalledWith("acc-1", "g-1"));
    expect(mockCancel).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId("journal-delete-confirm-secondary"));
    await waitFor(() => expect(mockCancel).toHaveBeenCalledWith("fraction-1", "acc-1"));
  });

  it("deletes an exchange's part with its whole exchange (SHX-040)", async () => {
    renderDialog(row({ type: "ShareExchangeReceived", operation }));
    const secondary = screen.getByTestId("journal-delete-confirm-secondary");
    expect(secondary.textContent).toBe("transaction.delete_the_exchange");
    fireEvent.click(secondary);
    await waitFor(() => expect(mockCancel).toHaveBeenCalledWith("fraction-1", "acc-1"));
  });

  it("ignores a second click while a deletion is on its way", async () => {
    let finish: (value: { error: null }) => void = () => {};
    mockRemove.mockReturnValue(new Promise((resolve) => (finish = resolve)));
    renderDialog(row({ operation }));
    fireEvent.click(screen.getByTestId("journal-delete-confirm"));
    await waitFor(() =>
      expect(screen.getByTestId("journal-delete-confirm").hasAttribute("disabled")).toBe(true),
    );
    fireEvent.click(screen.getByTestId("journal-delete-confirm"));
    finish({ error: null });
    await waitFor(() => expect(mockShowSnackbar).toHaveBeenCalled());
    expect(mockRemove).toHaveBeenCalledTimes(1);
  });

  it("names a spin-off's operation as the journal names it (SHX-052A)", () => {
    renderDialog(row({ operation: { ...operation, type: "ShareExchangeGiven", spinOff: true } }));
    expect(screen.getByText(/transaction.delete_operation_message/).textContent).toContain(
      '"operation":"transaction.type_spinoffgiven"',
    );
  });

  it("says why a deletion was refused", async () => {
    mockRemove.mockResolvedValue({ error: { key: "error.OperationGroupNotFound" } });
    const { onDeleted } = renderDialog(row({ operation }));
    fireEvent.click(screen.getByTestId("journal-delete-confirm"));
    await waitFor(() =>
      expect(mockShowSnackbar).toHaveBeenCalledWith("error.OperationGroupNotFound", "error"),
    );
    expect(onDeleted).not.toHaveBeenCalled();
  });
});
