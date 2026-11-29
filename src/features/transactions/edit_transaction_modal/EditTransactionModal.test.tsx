import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, Asset, Transaction } from "@/bindings";
import { useAppStore } from "@/lib/store";
import { EditTransactionModal } from "./EditTransactionModal";

// CSH-018 / TRX-064 — the asset combobox offers the core's list of non-cash assets, so the
// user cannot retarget a transaction onto a system Cash Asset (Deposit/Withdrawal owns
// that flow).
vi.mock("../shared/useNonCashAssets", () => ({
  // TRX-064 — the core's list: every asset but the Cash Assets.
  useNonCashAssets: () => [
    { id: "asset-stock-1", name: "Apple", class: "Stocks", is_archived: false, currency: "USD" },
    { id: "asset-bond-1", name: "Bond", class: "Bonds", is_archived: false, currency: "EUR" },
  ],
}));

vi.mock("@/ui/components/field/ComboboxField", () => ({
  ComboboxField: ({ id, items }: { id: string; items: { id: string; name: string }[] }) => (
    <div data-testid={`combobox-${id}`} data-item-ids={items.map((i) => i.id).join(",")} />
  ),
}));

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
    t: (key: string) => key,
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
  share_exchange_id: null,
  value_received: null,
  spin_off_percentage: null,
  operation_group_id: null,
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
        {
          id: "system-cash-eur",
          name: "Cash EUR",
          class: "Cash",
          is_archived: false,
          currency: "EUR",
        },
      ] as Asset[],
      accounts: [{ id: "account-1", name: "My Account", currency: "EUR" }] as Account[],
    });
  });

  // CSH-018 — Cash Assets are filtered out of the asset combobox.
  // CSH-018 / TRX-064 — the combobox offers the core's list of non-cash assets as is
  it("offers the core's list of non-cash assets", () => {
    render(<EditTransactionModal isOpen onClose={() => {}} transaction={FAKE_TX} />);
    const combobox = screen.getByTestId("combobox-edit-trx-asset");
    const itemIds = combobox.getAttribute("data-item-ids")?.split(",") ?? [];
    expect(itemIds).toEqual(["asset-stock-1", "asset-bond-1"]);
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
