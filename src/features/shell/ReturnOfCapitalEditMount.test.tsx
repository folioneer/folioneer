import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { decimalToDisplayed } from "@/lib/microUnits";
import { formatAmount } from "@/lib/shownFigures";
import { useAppStore } from "@/lib/store";
import { ReturnOfCapitalEditMount } from "./ReturnOfCapitalEditMount";

const { mockUseSearch, mockGetTransactions, mockShowSnackbar, mockValidateDraft, mockCorrect } =
  vi.hoisted(() => ({
    mockUseSearch: vi.fn(),
    mockGetTransactions: vi.fn(),
    mockShowSnackbar: vi.fn(),
    mockValidateDraft: vi.fn(),
    mockCorrect: vi.fn(),
  }));

vi.mock("@tanstack/react-router", () => ({
  useSearch: () => mockUseSearch(),
  useNavigate: () => vi.fn(),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, string>) =>
      vars?.account ? `${key}:${vars.account}:${vars.currency}` : key,
    i18n: { language: "en" },
  }),
}));
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));
vi.mock("@/features/transactions/gateway", () => ({
  transactionGateway: { getTransactions: (...a: unknown[]) => mockGetTransactions(...a) },
}));
vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn() } }));

// Only the gateways are replaced: the dialog and its hook are the real ones.
vi.mock("@/features/account_details/gateway", () => ({
  accountDetailsGateway: { validateTransactionDraft: mockValidateDraft },
}));
vi.mock("@/features/account_details/return_of_capital_transaction/gateway", () => ({
  returnOfCapitalGateway: { correctReturnOfCapital: mockCorrect },
}));

const recorded = {
  id: "tx-roc-1",
  account_id: "acc-1",
  asset_id: "asset-1",
  transaction_type: "ReturnOfCapital",
  date: "2026-05-12",
  quantity: "45",
  exchange_rate: 920_000,
  note: null,
  received_amount: 45_000_000,
  received_currency: "USD",
};
const params = {
  modal: "edit-return-of-capital",
  editTxId: "tx-roc-1",
  editTxAccountId: "acc-1",
  editTxAssetId: "asset-1",
};

const field = (id: string) => document.querySelector(`#edit-return-of-capital-${id}`);

describe("ReturnOfCapitalEditMount (ROC-030)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockValidateDraft.mockResolvedValue({
      status: "ok",
      data: { unit_price: 0, total_amount: 41_400_000, realized_pnl: null },
    });
    mockCorrect.mockResolvedValue({ status: "ok", data: null });
    useAppStore.setState({
      assets: [{ id: "asset-1", name: "Cascade Robotics", currency: "USD" }] as never,
      accounts: [{ id: "acc-1", name: "Brokerage account", currency: "EUR" }] as never,
    } as never);
  });

  it("renders nothing for another form's parameters", () => {
    mockUseSearch.mockReturnValue({ ...params, modal: "edit-dividend" });
    const { container } = render(<ReturnOfCapitalEditMount />);
    expect(container).toBeEmptyDOMElement();
    expect(mockGetTransactions).not.toHaveBeenCalled();
  });

  // #554's mock, `form-edit` — the return of capital as recorded, its asset and account
  // stated and not changeable, the rate between the two currencies, the core's total.
  it("opens the correction on the return of capital as recorded", async () => {
    mockUseSearch.mockReturnValue(params);
    mockGetTransactions.mockResolvedValue({ status: "ok", data: [recorded] });

    render(<ReturnOfCapitalEditMount />);

    expect(await screen.findByText("Cascade Robotics")).toBeInTheDocument();
    expect(mockGetTransactions).toHaveBeenCalledWith("acc-1", "asset-1");
    expect(field("locked-note")).toHaveTextContent(
      "return_of_capital.edit_locked_note:Brokerage account:EUR",
    );
    expect(screen.getByLabelText("return_of_capital.form_amount_label (USD)")).toHaveValue(
      decimalToDisplayed("45"),
    );
    expect(field("exchange-rate")).toHaveValue(decimalToDisplayed("0.92"));
    // TRX-062, TRX-063 — the total is the core's, and saving waits for its answer.
    await waitFor(() => expect(field("total")).toHaveValue(`${formatAmount(41_400_000)} EUR`));
    expect(field("save")).toBeEnabled();
  });

  // TRX-063 — while the check reports a problem, the total is unknown and nothing is saved.
  it("shows no total and keeps saving disabled while the check refuses", async () => {
    mockUseSearch.mockReturnValue(params);
    mockGetTransactions.mockResolvedValue({ status: "ok", data: [recorded] });
    mockValidateDraft.mockResolvedValue({ status: "error", error: { code: "AmountNotPositive" } });

    render(<ReturnOfCapitalEditMount />);

    await screen.findByText("Cascade Robotics");
    await waitFor(() => expect(mockValidateDraft).toHaveBeenCalled());
    expect(field("total")).toHaveValue("—");
    expect(field("save")).toBeDisabled();
  });

  // ROC-010 — a total recorded in the account's currency: its amount in euros, no rate.
  it("asks no rate for a total recorded in the account's currency", async () => {
    mockUseSearch.mockReturnValue(params);
    mockGetTransactions.mockResolvedValue({
      status: "ok",
      data: [{ ...recorded, received_currency: "EUR", exchange_rate: 1_000_000 }],
    });

    render(<ReturnOfCapitalEditMount />);

    expect(
      await screen.findByLabelText("return_of_capital.form_amount_label (EUR)"),
    ).toBeInTheDocument();
    expect(field("exchange-rate")).toBeNull();
  });

  // F27 — a read that fails is said, and the form does not open.
  it("says a failed read and opens nothing", async () => {
    mockUseSearch.mockReturnValue(params);
    mockGetTransactions.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });

    const { container } = render(<ReturnOfCapitalEditMount />);

    await waitFor(() => expect(mockShowSnackbar).toHaveBeenCalledTimes(1));
    expect(container).toBeEmptyDOMElement();
  });
});
