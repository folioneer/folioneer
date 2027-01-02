import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { useAppStore } from "@/lib/store";
import type { TransactionRowViewModel } from "../shared/presenter";
import { TransactionTable } from "./TransactionTable";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "fr" } }),
}));

const row = (over: Partial<TransactionRowViewModel> = {}): TransactionRowViewModel => ({
  id: "tx-1",
  accountId: "account-1",
  assetId: "asset-1",
  assetName: "Apple",
  accountName: "My Account",
  type: "Purchase",
  transferAccount: null,
  date: "2024-06-14",
  quantity: "10.000",
  exactQuantity: null,
  unitPrice: "100.000",
  exchangeRate: "1.000",
  fees: "0.000",
  totalAmount: "1000.000",
  note: null,
  realizedPnl: null,
  realizedPnlRaw: null,
  ...over,
});

const baseProps = {
  sortDirection: "desc" as const,
  onToggleSort: vi.fn(),
  onEditTransaction: vi.fn(),
  onDeleteTransaction: vi.fn(),
};

describe("TransactionTable", () => {
  // WOF-057 — a write-off's type reads with its reason; no unit price nor total.
  it("reads a write-off's type with its reason and shows no unit price", () => {
    render(
      <TransactionTable
        rows={[row({ id: "wof", type: "WriteOff", writeOffReason: "Lost", realizedPnl: "-2,000" })]}
        {...baseProps}
      />,
    );
    expect(document.querySelector("#txl-type-wof")?.textContent).toBe(
      "transaction.type_writeoff · write_off.short_reason_Lost",
    );
    expect(document.querySelector("#txl-unit-price-wof")?.textContent).toBe(
      "account_details.pnl_placeholder",
    );
  });

  // SHX-050 — a part of a share exchange reads as its type, and a side shows its cost per
  // unit and its cost, as a transfer's side does.
  it("reads a share exchange's side by its type, with its cost", () => {
    render(
      <TransactionTable
        rows={[row({ id: "shx", type: "ShareExchangeReceived" })]}
        {...baseProps}
      />,
    );
    expect(document.querySelector("#txl-type-shx")?.textContent).toBe(
      "transaction.type_shareexchangereceived",
    );
    expect(document.querySelector("#txl-unit-price-shx")?.textContent).toBe("100.000");
    expect(document.querySelector("#txl-total-shx")?.textContent).toBe("1000.000");
  });

  // TRF-056 — each part of a transfer names the other account, which opens it; a part
  // left alone names none.
  it("names the other account under each part of a transfer", () => {
    const onOpenAccount = vi.fn();
    const other = { id: "acc-2", name: "Wallet" };
    render(
      <TransactionTable
        rows={[
          row({ id: "out", type: "TransferOut", transferAccount: other }),
          row({ id: "in", type: "TransferIn", transferAccount: other }),
          row({
            id: "fee",
            type: "WriteOff",
            writeOffReason: "NetworkFee",
            transferAccount: other,
          }),
          row({ id: "alone", type: "TransferOut", transferAccount: null }),
        ]}
        {...baseProps}
        onOpenAccount={onOpenAccount}
      />,
    );
    expect(document.querySelector("#txl-transfer-out")?.textContent).toBe("transfer.to_account");
    expect(document.querySelector("#txl-transfer-in")?.textContent).toBe("transfer.from_account");
    expect(document.querySelector("#txl-transfer-fee")?.textContent).toBe(
      "transfer.part_of_transfer_to",
    );
    expect(document.querySelector("#txl-transfer-alone")).toBeNull();
    fireEvent.click(document.querySelector("#txl-transfer-in") as Element);
    expect(onOpenAccount).toHaveBeenCalledWith("acc-2");
  });

  // #521 (window.md § share-exchange-form) — each part of a share exchange names the asset on
  // its other side.
  it("names the asset on the other side under each part of a share exchange", () => {
    const other = { id: "asset-2", name: "Beta Group" };
    render(
      <TransactionTable
        rows={[
          row({ id: "given", type: "ShareExchangeGiven", shareExchangeAsset: other }),
          row({ id: "received", type: "ShareExchangeReceived", shareExchangeAsset: other }),
          row({ id: "plain", type: "Purchase", shareExchangeAsset: null }),
        ]}
        {...baseProps}
      />,
    );
    expect(document.querySelector("#txl-share-exchange-given")?.textContent).toBe(
      "share_exchange.line_given",
    );
    expect(document.querySelector("#txl-share-exchange-received")?.textContent).toBe(
      "share_exchange.line_received",
    );
    expect(document.querySelector("#txl-share-exchange-plain")).toBeNull();
  });

  // #972 — a double-click on a row opens its correction, as the pencil does; one on a control
  // inside the row keeps that control's action.
  it("opens a row's correction on a double-click, but not from a control inside it", () => {
    const onEditTransaction = vi.fn();
    const onOpenAccount = vi.fn();
    render(
      <TransactionTable
        rows={[
          row({ id: "out", type: "TransferOut", transferAccount: { id: "acc-2", name: "Wallet" } }),
        ]}
        {...baseProps}
        onEditTransaction={onEditTransaction}
        onOpenAccount={onOpenAccount}
      />,
    );
    fireEvent.doubleClick(document.querySelector("#txl-qty-out") as Element);
    expect(onEditTransaction).toHaveBeenCalledWith("out");
    onEditTransaction.mockClear();
    fireEvent.doubleClick(document.querySelector("#txl-transfer-out") as Element);
    fireEvent.doubleClick(document.querySelector("#txl-delete-out") as Element);
    expect(onEditTransaction).not.toHaveBeenCalled();
  });

  it("hides the Asset column by default", () => {
    render(<TransactionTable rows={[row()]} {...baseProps} />);
    expect(screen.queryByText("transaction.column_asset")).not.toBeInTheDocument();
    expect(screen.queryByText("Apple")).not.toBeInTheDocument();
  });

  it("renders the Asset column and asset name when showAssetColumn is set", () => {
    render(<TransactionTable rows={[row()]} showAssetColumn {...baseProps} />);
    expect(screen.getByText("transaction.column_asset")).toBeInTheDocument();
    expect(screen.getByText("Apple")).toBeInTheDocument();
  });

  it("emits edit and delete intents keyed by transaction id", async () => {
    const onEditTransaction = vi.fn();
    const onDeleteTransaction = vi.fn();
    const user = userEvent.setup();
    render(
      <TransactionTable
        rows={[row({ id: "tx-9" })]}
        {...baseProps}
        onEditTransaction={onEditTransaction}
        onDeleteTransaction={onDeleteTransaction}
      />,
    );
    await user.click(screen.getByRole("button", { name: "action.edit" }));
    await user.click(screen.getByRole("button", { name: "action.delete" }));
    expect(onEditTransaction).toHaveBeenCalledWith("tx-9");
    expect(onDeleteTransaction).toHaveBeenCalledWith("tx-9");
  });

  it("renders the date in locale-numeric format", () => {
    render(<TransactionTable rows={[row({ date: "2024-06-14" })]} {...baseProps} />);
    expect(screen.getByText("14/06/2024")).toBeInTheDocument();
  });

  it("renders the money placeholder for a FreeShares row's unit price and total", () => {
    render(
      <TransactionTable
        rows={[row({ id: "fs", type: "FreeShares", unitPrice: "0.000", totalAmount: "0.000" })]}
        {...baseProps}
      />,
    );
    // unit-price and total cells fall back to the placeholder; the placeholder
    // key also renders in the (null) realized-P&L cell → 3 occurrences.
    expect(screen.getAllByText("account_details.pnl_placeholder")).toHaveLength(3);
  });

  it("renders the money placeholder for a ManagementFee row's unit price and total (FEE-055)", () => {
    render(
      <TransactionTable
        rows={[row({ id: "mf", type: "ManagementFee", unitPrice: "0.000", totalAmount: "0.000" })]}
        {...baseProps}
      />,
    );
    // unit-price and total cells fall back to the placeholder; the placeholder
    // key also renders in the (null) realized-P&L cell → 3 occurrences.
    expect(screen.getAllByText("account_details.pnl_placeholder")).toHaveLength(3);
  });

  it("renders the money placeholder for an Interest row's unit price and total (INT-030)", () => {
    render(
      <TransactionTable
        rows={[row({ id: "int", type: "Interest", unitPrice: "0.000", totalAmount: "0.000" })]}
        {...baseProps}
      />,
    );
    // unit-price and total cells fall back to the placeholder; the placeholder
    // key also renders in the (null) realized-P&L cell → 3 occurrences.
    expect(screen.getAllByText("account_details.pnl_placeholder")).toHaveLength(3);
  });

  it("renders the money placeholder for a Split row's unit price and total (SPL-060)", () => {
    render(
      <TransactionTable
        rows={[
          row({
            id: "spl",
            type: "Split",
            quantity: "×2",
            exactQuantity: null,
            unitPrice: "0.000",
            totalAmount: "0.000",
          }),
        ]}
        {...baseProps}
      />,
    );
    // unit-price and total cells fall back to the placeholder; the placeholder
    // key also renders in the (null) realized-P&L cell → 3 occurrences.
    expect(screen.getAllByText("account_details.pnl_placeholder")).toHaveLength(3);
    // SPL-060 — the quantity column carries the ×N ratio label.
    expect(screen.getByText("×2")).toBeInTheDocument();
  });

  it("colours a positive realized P&L as a gain", () => {
    render(
      <TransactionTable
        rows={[row({ id: "pos", realizedPnl: "120.000", realizedPnlRaw: 120 * 1_000_000 })]}
        {...baseProps}
      />,
    );
    const pnl = screen.getByText("120.000");
    expect(pnl).toHaveClass("text-m3-gain");
  });

  it("colours a negative realized P&L as a loss", () => {
    render(
      <TransactionTable
        rows={[row({ id: "neg", realizedPnl: "-50.000", realizedPnlRaw: -50 * 1_000_000 })]}
        {...baseProps}
      />,
    );
    expect(screen.getByText("-50.000")).toHaveClass("text-m3-loss");
  });

  it("replaces Total Amount with Cash out/in/Balance in cashStatement mode", () => {
    render(
      <TransactionTable
        rows={[row({ cashOut: "300,000", cashIn: "", balance: "700,000" })]}
        {...baseProps}
        cashStatement
      />,
    );
    expect(screen.getByText("transaction.column_cash_out")).toBeInTheDocument();
    expect(screen.getByText("transaction.column_cash_in")).toBeInTheDocument();
    expect(screen.getByText("transaction.column_balance")).toBeInTheDocument();
    expect(screen.queryByText("transaction.column_total_amount")).not.toBeInTheDocument();
    expect(document.getElementById("txl-cash-out-tx-1")).toHaveTextContent("300,000");
    expect(document.getElementById("txl-balance-tx-1")).toHaveTextContent("700,000");
    // Empty cash-in cell falls back to the neutral placeholder.
    expect(document.getElementById("txl-cash-in-tx-1")).toHaveTextContent(
      "account_details.pnl_placeholder",
    );
  });

  // AGT-045 — the journal says which agent session recorded a row, and nothing for a row
  // the owner typed; the per-asset list has no such column.
  // IMP-054 — an added deposit shows its chip, with its hint.
  // #1226's mock — in the journal, a note reads on a line of its own, whatever the type.
  it("shows a transaction's note under it, over every column, in the journal only", () => {
    const rows = [row({ id: "noted", note: "Custody fees" }), row({ id: "bare" })];
    const { rerender } = render(
      <TransactionTable rows={rows} {...baseProps} cashStatement showAssetColumn />,
    );
    const note = document.querySelector<HTMLTableCellElement>("#txl-note-noted");
    expect(note).toHaveTextContent("Custody fees");
    expect(note?.colSpan).toBe(document.querySelectorAll("thead th").length);
    expect(document.querySelector("#txl-note-bare")).toBeNull();

    rerender(<TransactionTable rows={rows} {...baseProps} />);
    expect(document.querySelector("#txl-note-noted")).toBeNull();
  });

  it("marks an added deposit in the journal", () => {
    render(
      <TransactionTable
        rows={[row({ id: "added", addedDeposit: true })]}
        {...baseProps}
        cashStatement
      />,
    );
    const chip = document.getElementById("txl-added-deposit-chip-added");
    expect(chip).toHaveTextContent("transaction.added_deposit");
    expect(chip).toHaveAttribute("title", "transaction.added_deposit_hint");
  });

  it("shows the agent session that recorded a row, in the journal only", () => {
    const rows = [
      row({
        id: "by-agent",
        recordedBy: { agent: "Claude Code", sessionStartedAt: "2026-10-09T14:32:00" },
      }),
      row({ id: "typed" }),
    ];
    const { unmount } = render(<TransactionTable rows={rows} {...baseProps} cashStatement />);

    expect(screen.getByText("transaction.column_recorded_by")).toBeInTheDocument();
    const marked = document.getElementById("txl-recorded-by-by-agent") as HTMLElement;
    expect(marked).toHaveTextContent("Claude Code");
    expect(marked).toHaveTextContent("transaction.recorded_by_session");
    expect(document.getElementById("txl-recorded-by-chip-by-agent")).not.toBeNull();
    expect(marked.querySelector("[title]")).toHaveAttribute(
      "title",
      "transaction.recorded_by_agent",
    );
    expect(document.getElementById("txl-recorded-by-typed")).toBeEmptyDOMElement();

    unmount();
    render(<TransactionTable rows={rows} {...baseProps} />);
    expect(screen.queryByText("transaction.column_recorded_by")).not.toBeInTheDocument();
    expect(document.getElementById("txl-recorded-by-by-agent")).toBeNull();
  });

  // ACC-061 — nor in an archived account.
  it("offers no correction in an archived account", () => {
    render(<TransactionTable rows={[row({ id: "old" })]} {...baseProps} readOnly />);
    expect(document.querySelector("#txl-row-old")).not.toBeNull();
    expect(document.querySelector("#txl-edit-old")).toBeNull();
    expect(document.querySelector("#txl-delete-old")).toBeNull();
  });

  // DEM-020 — in the demo, a row offers no edit nor deletion, and a double-click opens nothing.
  it("offers no correction in the demo", () => {
    useAppStore.setState({ demo: { available: true, open: true } });
    const onEditTransaction = vi.fn();
    render(
      <TransactionTable
        rows={[row({ id: "demo" })]}
        {...baseProps}
        onEditTransaction={onEditTransaction}
      />,
    );
    expect(document.querySelector("#txl-edit-demo")).toBeNull();
    expect(document.querySelector("#txl-delete-demo")).toBeNull();
    fireEvent.doubleClick(document.querySelector("#txl-qty-demo") as Element);
    expect(onEditTransaction).not.toHaveBeenCalled();
    useAppStore.setState({ demo: { available: true, open: false } });
  });
});
