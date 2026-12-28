import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Account } from "@/bindings";
import { OpenBalanceModal } from "@/features/account_details/open_balance/OpenBalanceModal";
import { useAssetCreationRequest } from "@/lib/assetCreationRequest";
import { useAppStore } from "@/lib/store";
import { AssetCreationMount } from "./AssetCreationMount";

const { portfolio, createAsset, openHolding } = vi.hoisted(() => ({
  portfolio: { assets: [] as unknown[] },
  createAsset: vi.fn(),
  openHolding: vi.fn(),
}));

vi.mock("@/features/account_details/gateway", () => ({
  accountDetailsGateway: {
    validateOpeningBalanceDraft: async () => ({ status: "ok", data: { zero_cost: false } }),
    openHolding,
  },
}));

vi.mock("@/features/assets/gateway", () => ({
  assetGateway: {
    lookupAsset: vi.fn(),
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

const created = { id: "asset-new", name: "Newco", reference: "NEW", currency: "EUR" };

const field = (id: string) => document.getElementById(id) as HTMLInputElement;

// WEB-S3 — the first position, with no asset in the portfolio.
describe("a new asset asked from the position form", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    portfolio.assets = [];
    createAsset.mockImplementation(async () => {
      portfolio.assets = [created];
      return { status: "ok", data: created };
    });
    openHolding.mockResolvedValue({ status: "ok", data: {} });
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
        <OpenBalanceModal
          isOpen
          onClose={vi.fn()}
          accountId="account-1"
          accountName="PEA"
          assetId=""
          assetName=""
          onSubmitSuccess={vi.fn()}
        />
        <AssetCreationMount />
      </>,
    );
    await user.type(field("ob-quantity"), "12");
    await user.type(field("ob-total-cost"), "480");
    await user.click(field("ob-asset-select"));
    await screen.findByRole("option", { name: "open_balance.form_asset_none" });
    await user.type(field("ob-asset-select"), "Newco");
    await user.click(await screen.findByRole("option", { name: "asset.create_new" }));
    await waitFor(() => expect(field("web-lookup-keyword-input")).toHaveValue("Newco"));
  };

  const expectValuesKept = () => {
    expect(field("ob-quantity")).toHaveValue("12");
    expect(field("ob-total-cost")).toHaveValue("480");
  };

  it("keeps the position typed, takes the asset filled in by hand and is saved with it", async () => {
    await typeThenAskForNewco();
    fireEvent.click(field("web-lookup-fill-manually"));
    expect(field("add-asset-name")).toHaveValue("Newco");
    fireEvent.change(field("add-asset-reference"), { target: { value: "NEW" } });
    fireEvent.submit(field("add-asset-form"));

    await waitFor(() => expect(field("ob-asset-select")).toHaveValue("Newco"));
    await waitFor(() => expect(field("add-asset-form")).toBeNull());
    expect(createAsset).toHaveBeenCalledWith(expect.objectContaining({ name: "Newco" }));
    expectValuesKept();

    fireEvent.submit(field("ob-form"));
    await waitFor(() =>
      expect(openHolding).toHaveBeenCalledWith(
        expect.objectContaining({
          account_id: "account-1",
          asset_id: "asset-new",
          quantity: "12",
          total_cost: 480_000_000,
        }),
      ),
    );
  });

  it("stays as it was, with no asset, when the lookup is closed", async () => {
    await typeThenAskForNewco();
    fireEvent.click(field("web-lookup-dialog-close"));
    expect(field("ob-asset-select")).toHaveValue("Newco");
    expect(createAsset).not.toHaveBeenCalled();
    expectValuesKept();
  });
});
