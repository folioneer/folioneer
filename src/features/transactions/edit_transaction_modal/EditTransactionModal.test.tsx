import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, Asset, Transaction } from "@/bindings";
import { useAppStore } from "@/lib/store";
import { EditTransactionModal } from "./EditTransactionModal";

vi.mock("./useEditTransactionModal", () => ({
  useEditTransactionModal: vi.fn(() => ({
    formData: {
      assetId: "asset-stock-1",
      accountId: "account-1",
      date: "2024-01-01",
      quantity: "1",
      unitPrice: "100",
      exchangeRate: "1",
      fees: "0",
      note: "",
    },
    totalAmountDisplay: "100",
    error: null,
    isSubmitting: false,
    isFormValid: true,
    fieldErrors: {},
    problemHint: null,
    recordPrice: false,
    setRecordPrice: vi.fn(),
    handleChange: vi.fn(),
    handleSubmit: vi.fn(),
  })),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, string>) =>
      vars ? [key, ...Object.values(vars)].join(" ") : key,
    i18n: { language: "en" },
  }),
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

const FAKE_TX: Transaction = {
  id: "tx-1",
  account_id: "account-1",
  asset_id: "asset-stock-1",
  transaction_type: "Purchase",
  date: "2024-01-01",
  quantity: "1",
  unit_price: 100_000_000,
  exchange_rate: 1_000_000,
  fees: 0,
  total_amount: 100_000_000,
  note: null,
  realized_pnl: null,
  created_at: "2024-01-01T00:00:00Z",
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
};

describe("EditTransactionModal", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({
      assets: [
        {
          id: "asset-stock-1",
          name: "Apple",
          class: "Stocks",
          is_archived: false,
          currency: "USD",
        },
      ] as Asset[],
      accounts: [{ id: "account-1", name: "My Account", currency: "EUR" }] as Account[],
    });
  });

  // TRX-S1 — a correction keeps the account and the asset: the window names both, says how to
  // move the transaction, and offers to change neither.
  it.each(["Purchase", "Sell", "OpeningBalance"] as const)(
    "names the account and the asset of a %s without offering to change them",
    (transaction_type) => {
      const { container } = render(
        <EditTransactionModal
          isOpen
          onClose={() => {}}
          transaction={{ ...FAKE_TX, transaction_type }}
        />,
      );
      expect(container.querySelector("#edit-trx-asset")).toHaveTextContent("Apple");
      expect(container.querySelector("#edit-trx-locked-note")).toHaveTextContent(
        "transaction.edit_locked_note My Account EUR",
      );
      expect(container.querySelector("#edit-trx-account")).toBeNull();
      expect(container.querySelector("select, [role=combobox], input#edit-trx-asset")).toBeNull();
    },
  );

  // TRX-S7 / TRX-051 — an opening balance is corrected with its rate, named by both currencies,
  // and its cost in the account's; in the account's currency no rate is asked.
  it("asks for the rate of an opening balance in another currency only", () => {
    const opening = { ...FAKE_TX, transaction_type: "OpeningBalance" as const };
    const props = { isOpen: true, onClose: () => {}, transaction: opening };
    const { unmount } = render(<EditTransactionModal {...props} />);
    expect(
      screen.getByLabelText(/open_balance\.form_total_cost_label \(EUR\)/),
    ).toBeInTheDocument();
    expect(screen.getByLabelText(/open_balance\.form_rate_label USD EUR/)).toBeRequired();
    expect(screen.getByText("open_balance.form_rate_use")).toBeInTheDocument();
    unmount();

    useAppStore.setState({
      accounts: [{ id: "account-1", name: "My Account", currency: "USD" }] as Account[],
    });
    render(<EditTransactionModal {...props} />);
    expect(document.getElementById("edit-trx-exchange-rate")).toBeNull();
  });

  // FRA-030 — a Fraction's rate and fees are not typed: neither is asked, and its cash is the
  // total it was corrected by.
  it("asks a Fraction neither a rate nor fees", async () => {
    const { useEditTransactionModal } = await import("./useEditTransactionModal");
    const base = vi.mocked(useEditTransactionModal).getMockImplementation();
    vi.mocked(useEditTransactionModal).mockImplementation((props) => ({
      ...(base?.(props) as ReturnType<typeof useEditTransactionModal>),
      isFraction: true,
      isTotalEntryEligible: true,
      isTotalMode: true,
      entryMode: "total",
      totalAmountInput: "10",
      handleTotalAmountChange: vi.fn(),
      handleEntryModeChange: vi.fn(),
    }));
    const { container } = render(
      <EditTransactionModal
        isOpen
        onClose={() => {}}
        transaction={{ ...FAKE_TX, transaction_type: "Fraction" }}
      />,
    );
    expect(container.querySelector("#edit-trx-exchange-rate")).toBeNull();
    expect(container.querySelector("#edit-trx-fees")).toBeNull();
    expect(container.querySelector("#edit-trx-total")).not.toBeNull();
  });
});
