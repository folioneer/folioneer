import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, Asset, AssetLookupResult } from "@/bindings";
import { AddTransactionModal } from "@/features/transactions/add_transaction/AddTransactionModal";
import { AddTransactionPage } from "@/features/transactions/add_transaction_page/AddTransactionPage";
import { useAssetCreationRequest } from "@/lib/assetCreationRequest";
import { useAppStore } from "@/lib/store";
import { AssetCreationMount } from "./AssetCreationMount";

const { portfolio, navigate, assetsChanged, lookupAsset, createAsset } = vi.hoisted(() => ({
  portfolio: { assets: [] as unknown[] },
  navigate: vi.fn(),
  assetsChanged: { tell: (_type: string) => {} },
  lookupAsset: vi.fn(),
  createAsset: vi.fn(),
}));

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigate,
  useSearch: () => ({ prefillAssetId: undefined, prefillAccountId: undefined }),
}));

vi.mock("@/features/transactions/gateway", () => ({
  transactionGateway: {
    getNonCashAssets: async () => ({ status: "ok", data: portfolio.assets }),
    subscribeToEvents: async (tell: (type: string) => void) => {
      assetsChanged.tell = tell;
      return () => {};
    },
    validateTransactionDraft: async () => ({ status: "error", error: { code: "AssetMissing" } }),
  },
}));

vi.mock("@/features/transactions/useTransactions", () => ({
  useTransactions: () => ({ buyHolding: vi.fn() }),
}));

vi.mock("@/features/assets/gateway", () => ({
  assetGateway: {
    lookupAsset,
    createAsset,
    getAssetsWithArchived: async () => ({ status: "ok", data: portfolio.assets }),
    getSupportedExchanges: async () => [],
    proposeAssetReference: async () => "",
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() } }));

const found: AssetLookupResult = {
  name: "Newco SA",
  reference: "NEW",
  isin: "FR0000000001",
  currency: "EUR",
  asset_class: "Stocks",
  exchange: null,
};
const created = { id: "asset-new", name: "Newco SA", reference: "NEW", currency: "EUR" };

const field = (id: string) => document.getElementById(id) as HTMLInputElement;

// WEB-S1, WEB-S2 — from each form that records a purchase.
describe.each([
  ["dialog", () => <AddTransactionModal isOpen onClose={() => {}} />],
  ["page", () => <AddTransactionPage />],
])("a new asset asked from the purchase %s", (_name, form) => {
  beforeEach(() => {
    vi.clearAllMocks();
    portfolio.assets = [];
    lookupAsset.mockResolvedValue({ status: "ok", data: [found] });
    createAsset.mockImplementation(async () => {
      portfolio.assets = [created];
      return { status: "ok", data: created };
    });
    act(() => useAssetCreationRequest.getState().close());
    useAppStore.setState({
      assets: [],
      accounts: [{ id: "account-1", name: "PEA", currency: "EUR" }] as Account[],
    });
  });

  const typeThenAskForNewco = async () => {
    const user = userEvent.setup();
    render(
      <>
        {form()}
        <AssetCreationMount />
      </>,
    );
    await user.selectOptions(field("trx-account"), "account-1");
    await user.type(field("trx-quantity"), "12");
    await user.type(field("trx-unit-price"), "34.5");
    await user.type(field("trx-fees"), "2");
    await user.type(field("trx-note"), "first one");
    await user.type(field("trx-asset"), "Newco");
    await user.click(await screen.findByRole("option", { name: "asset.create_new" }));
    await waitFor(() => expect(field("web-lookup-keyword-input")).toHaveValue("Newco"));
  };

  const expectValuesKept = () => {
    expect(field("trx-account")).toHaveValue("account-1");
    expect(field("trx-quantity")).toHaveValue("12");
    expect(field("trx-unit-price")).toHaveValue("34.5");
    expect(field("trx-fees")).toHaveValue("2");
    expect(field("trx-note")).toHaveValue("first one");
    expect(navigate).not.toHaveBeenCalled();
  };

  it("keeps every value typed and takes the asset found and saved", async () => {
    await typeThenAskForNewco();
    fireEvent.click(field("web-lookup-keyword-submit"));
    await waitFor(() => expect(field("web-lookup-result-NEW-none")).toBeInTheDocument());
    fireEvent.click(field("web-lookup-result-NEW-none"));
    fireEvent.submit(field("add-asset-form"));
    await waitFor(() => expect(createAsset).toHaveBeenCalled());
    act(() => assetsChanged.tell("AssetUpdated"));

    await waitFor(() => expect(field("trx-asset")).toHaveValue("Newco SA"));
    expect(field("add-asset-form")).toBeNull();
    expectValuesKept();
  });

  it("stays as it was, with no asset, when the lookup is closed", async () => {
    await typeThenAskForNewco();
    fireEvent.click(field("web-lookup-dialog-close"));
    expect(field("web-lookup-dialog")).toBeNull();
    expect(field("trx-asset")).toHaveValue("Newco");
    expect(createAsset).not.toHaveBeenCalled();
    expect(useAppStore.getState().assets).toEqual([] as Asset[]);
    expectValuesKept();
  });
});
