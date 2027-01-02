import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, Asset, TransactionDraft } from "@/bindings";
import { setDisplayLocale } from "@/lib/displayLocale";
import { useAppStore } from "@/lib/store";
import { AddTransactionPage } from "./AddTransactionPage";

// The page on its real form: which currencies ask for a rate (TRX-023A).
const { mockBuyHolding, mockValidateDraft, search } = vi.hoisted(() => ({
  mockBuyHolding: vi.fn(),
  mockValidateDraft: vi.fn(),
  search: vi.fn(),
}));

vi.mock("../gateway", () => ({
  transactionGateway: { validateTransactionDraft: mockValidateDraft, recordAssetPrice: vi.fn() },
}));
vi.mock("../useTransactions", () => ({
  useTransactions: () => ({ buyHolding: mockBuyHolding }),
}));
vi.mock("../shared/useNonCashAssets", () => ({
  useNonCashAssets: () => useAppStore.getState().assets,
}));
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
  useSearch: () => search(),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const rateField = () => document.getElementById("trx-exchange-rate") as HTMLInputElement | null;
const save = () => document.querySelector<HTMLButtonElement>("button[type=submit]");
const type = (id: string, value: string) =>
  fireEvent.change(document.getElementById(id) as HTMLInputElement, { target: { value } });

/** Picks the asset in its field. */
const pickAsset = async (name: string) => {
  const user = userEvent.setup();
  await user.type(document.getElementById("trx-asset") as HTMLInputElement, name);
  await user.click(await screen.findByRole("option", { name: new RegExp(name) }));
};

describe("AddTransactionPage — the exchange rate (TRX-023A)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    setDisplayLocale("en");
    // The core's check on what matters here: a rate that is not positive is refused.
    mockValidateDraft.mockImplementation(async ({ entered }: TransactionDraft) =>
      entered.exchange_rate > 0
        ? { status: "ok", data: { unit_price: 50_000_000, total_amount: 540_000_000 } }
        : { status: "error", error: { code: "ExchangeRateNotPositive" } },
    );
    mockBuyHolding.mockResolvedValue({ data: { id: "tx-1" }, error: null });
    useAppStore.setState({
      assets: [
        { id: "asset-eur", name: "Invented SA", class: "Stocks", currency: "EUR" },
        { id: "asset-usd", name: "Invented Inc", class: "Stocks", currency: "USD" },
      ] as Asset[],
      accounts: [
        { id: "account-usd", name: "Dollars", currency: "USD" },
        { id: "account-eur", name: "Euros", currency: "EUR" },
      ] as Account[],
    });
  });

  // TRX-S2 — an asset in euros bought from an account in dollars.
  it("asks for the rate of a EUR asset in a USD account, and saves only once it is typed", async () => {
    search.mockReturnValue({ prefillAccountId: "account-usd" });
    render(<AddTransactionPage />);
    await pickAsset("Invented SA");
    expect(rateField()).toHaveValue("");
    type("trx-quantity", "10");
    type("trx-unit-price", "50");
    await waitFor(() => expect(mockValidateDraft).toHaveBeenCalled());
    expect(save()).toBeDisabled();

    type("trx-exchange-rate", "1.08");
    await waitFor(() => expect(save()).toBeEnabled());
    fireEvent.submit(document.getElementById("add-transaction-form") as HTMLFormElement);
    await waitFor(() =>
      expect(mockBuyHolding).toHaveBeenCalledWith(
        expect.objectContaining({ asset_id: "asset-eur", exchange_rate: 1_080_000 }),
      ),
    );
  });

  // TRX-S3 — an asset in the account's currency.
  it("asks for no rate in the account's currency, even after one was typed for another account", async () => {
    search.mockReturnValue({});
    render(<AddTransactionPage />);
    await pickAsset("Invented Inc");
    expect(rateField()).toBeNull();

    type("trx-account", "account-eur");
    type("trx-exchange-rate", "0.92");
    type("trx-account", "account-usd");
    expect(rateField()).toBeNull();
    await waitFor(() =>
      expect(mockValidateDraft).toHaveBeenLastCalledWith(
        expect.objectContaining({
          account_id: "account-usd",
          entered: expect.objectContaining({ exchange_rate: 1_000_000 }),
        }),
      ),
    );

    // Back between two currencies, the earlier rate is not proposed.
    type("trx-account", "account-eur");
    expect(rateField()).toHaveValue("");
  });
});
