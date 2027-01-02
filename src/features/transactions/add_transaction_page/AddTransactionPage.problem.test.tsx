import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, Asset, TransactionDraft } from "@/bindings";
import { useAppStore } from "@/lib/store";
import { AddTransactionPage } from "./AddTransactionPage";

// The page on its real form: why Save is disabled (TRX-067).
const { mockValidateDraft } = vi.hoisted(() => ({ mockValidateDraft: vi.fn() }));

vi.mock("../gateway", () => ({
  transactionGateway: { validateTransactionDraft: mockValidateDraft, recordAssetPrice: vi.fn() },
}));
vi.mock("../useTransactions", () => ({ useTransactions: () => ({ buyHolding: vi.fn() }) }));
vi.mock("../shared/useNonCashAssets", () => ({
  useNonCashAssets: () => useAppStore.getState().assets,
}));
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
  useSearch: () => ({}),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const type = (id: string, value: string) =>
  fireEvent.change(document.getElementById(id) as HTMLInputElement, { target: { value } });
const save = () => document.getElementById("trx-page-save");

/** Picks the asset in its field. */
const pickAsset = async (name: string) => {
  const user = userEvent.setup();
  await user.type(document.getElementById("trx-asset") as HTMLInputElement, name);
  await user.click(await screen.findByRole("option", { name: new RegExp(name) }));
};

describe("AddTransactionPage — why Save is disabled (TRX-067, #1210)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    // The core's first problem: the account, then the quantity.
    mockValidateDraft.mockImplementation(async (draft: TransactionDraft) => ({
      status: "error",
      error: { code: draft.account_id ? "QuantityNotPositive" : "AccountMissing" },
    }));
    useAppStore.setState({
      assets: [
        { id: "asset-eur", name: "Invented SA", class: "Stocks", currency: "EUR" },
      ] as Asset[],
      accounts: [{ id: "account-eur", name: "Euros", currency: "EUR" }] as Account[],
    });
  });

  it("says what to enter beside Save while the field is untouched", async () => {
    render(<AddTransactionPage />);
    expect(await screen.findByText("transaction.hint_select_account")).toHaveAttribute(
      "role",
      "status",
    );
    expect(save()).toBeDisabled();
  });

  it("says what is wrong on the field once it was typed in", async () => {
    render(<AddTransactionPage />);
    await pickAsset("Invented SA");
    type("trx-account", "account-eur");
    type("trx-quantity", "0");
    await waitFor(() => expect(document.getElementById("trx-quantity")).toBeInvalid());
    expect(screen.getByText("error.QuantityNotPositive")).toBeInTheDocument();
    expect(document.getElementById("trx-hint")).toBeNull();
    expect(save()).toBeDisabled();
  });
});
