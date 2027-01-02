import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Asset, AssetPrice } from "@/bindings";
import { i18n } from "@/i18n";
import { useAppStore } from "@/lib/store";
import { formatIsoDateNumeric, todayIso } from "@/ui/format/date";
import { AssetPricesMount } from "./AssetPricesMount";

// The window on its real form and hooks, as the list of assets opens it.
const gateway = vi.hoisted(() => ({
  getAssetPrices: vi.fn(),
  recordAssetPrice: vi.fn(),
  blockAssetPriceRefresh: vi.fn(),
}));
vi.mock("@/features/account_details/gateway", () => ({
  accountDetailsGateway: gateway,
  useCachedAssets: () => useAppStore((state) => state.assets),
}));
const navigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigate,
  useSearch: () => ({ modal: "asset-prices", pricesAssetId: "fund" }),
}));
vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() } }));

const fund = {
  id: "fund",
  name: "Fonds Ardent",
  currency: "EUR",
  is_archived: false,
  price_refresh_blocked: false,
} as Asset;
const element = (id: string) => document.getElementById(id) as HTMLInputElement;
const shown = async (asset: Asset, prices: AssetPrice[] = []) => {
  useAppStore.setState({ assets: [asset], fetchAssets: vi.fn() });
  gateway.getAssetPrices.mockResolvedValue({ status: "ok", data: prices });
  render(<AssetPricesMount />);
  await waitFor(() => expect(document.querySelector(".animate-pulse")).toBeNull());
};

beforeEach(async () => {
  vi.clearAllMocks();
  useAppStore.setState({ hasExternalProvider: true });
  await i18n.changeLanguage("en");
});

describe("AssetPricesMount (MKT-070)", () => {
  it("mkt_s18 records today's price of an asset no account holds", async () => {
    gateway.recordAssetPrice.mockResolvedValue({ status: "ok", data: null });
    await shown(fund);
    fireEvent.click(element("price-history-empty-add"));
    expect(element("price-modal-asset")).toHaveValue("Fonds Ardent");
    expect(element("price-modal-asset")).toHaveAttribute("readonly");
    expect(element("price-modal-date")).toHaveValue(formatIsoDateNumeric(todayIso(), "en"));
    fireEvent.change(element("price-modal-price"), { target: { value: "104.20" } });
    fireEvent.click(element("price-modal-submit"));
    await waitFor(() =>
      expect(gateway.recordAssetPrice).toHaveBeenCalledWith("fund", todayIso(), 104.2),
    );
  });

  it("mkt_s20 has the price of an archived asset typed by hand", async () => {
    gateway.blockAssetPriceRefresh.mockResolvedValue({ status: "ok", data: null });
    await shown({ ...fund, is_archived: true });
    fireEvent.click(element("price-history-fetch-automatically"));
    await waitFor(() => expect(gateway.blockAssetPriceRefresh).toHaveBeenCalledWith("fund"));
  });

  it("fills no history, which depends on an account", async () => {
    await shown(fund);
    expect(screen.getByRole("checkbox")).toBeInTheDocument();
    expect(element("price-history-backfill")).toBeNull();
  });

  it("offers no choice where nothing can be fetched (MKT-212)", async () => {
    useAppStore.setState({ hasExternalProvider: false });
    await shown(fund);
    expect(screen.queryByRole("checkbox")).toBeNull();
  });

  it("leaves the address once it is closed", async () => {
    await shown(fund);
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    const arg = navigate.mock.calls.at(-1)?.[0] as { search: (prev: object) => object };
    const left = arg.search({ modal: "asset-prices", pricesAssetId: "fund" });
    expect(left).toEqual({ modal: undefined, pricesAssetId: undefined });
  });
});
