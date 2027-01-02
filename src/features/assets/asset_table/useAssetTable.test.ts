import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Asset, AssetListLine } from "@/bindings";
import { useAppStore } from "@/lib/store";
import { useAssetTable } from "./useAssetTable";

const mockGetOtherListings = vi.fn();
const mockGetAssetList = vi.fn();
let tell: (type: string) => void = () => {};
vi.mock("../gateway", () => ({
  assetGateway: {
    getOtherListings: () => mockGetOtherListings(),
    getAssetList: () => mockGetAssetList(),
    subscribeToEvents: async (callback: (type: string) => void) => {
      tell = callback;
      return () => {};
    },
  },
}));

const showSnackbarMock = vi.fn();
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => showSnackbarMock,
}));

const navigateMock = vi.fn();
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigateMock,
}));

const FRENCH: Record<string, string> = {
  "asset.class.Stocks": "Actions",
  "asset.class.Bonds": "Obligations",
};
const asKey = vi.hoisted(() => (key: string) => key);
const translation = vi.hoisted(() => ({ t: asKey, i18n: { language: "fr" } }));
vi.mock("react-i18next", () => ({ useTranslation: () => translation }));

const makeAsset = (overrides: Partial<Asset> = {}): Asset => ({
  id: "a1",
  name: "Apple",
  reference: "AAPL",
  isin: null,
  class: "Stocks",
  currency: "USD",
  risk_level: 4,
  is_archived: false,
  price_refresh_blocked: false,
  interest_bearing: false,
  kind: "Custom",
  ...overrides,
  exchange: null,
});

const makeListing = (asset_id: string, overrides: Partial<AssetListLine> = {}): AssetListLine => ({
  asset_id,
  last_price: null,
  last_price_date: null,
  price_outdated: false,
  quantity: null,
  held_in: [],
  ...overrides,
});

const activeAsset = makeAsset({
  id: "active",
  name: "Apple",
  reference: "AAPL",
  isin: null,
});
const archivedAsset = makeAsset({
  id: "archived",
  name: "Bond Fund",
  reference: "BND",
  isin: null,
  is_archived: true,
  exchange: null,
});

describe("useAssetTable", () => {
  beforeEach(() => {
    navigateMock.mockClear();
    showSnackbarMock.mockClear();
    mockGetOtherListings.mockReset();
    mockGetOtherListings.mockResolvedValue({ status: "ok", data: [] });
    mockGetAssetList.mockReset();
    mockGetAssetList.mockResolvedValue({ status: "ok", data: [] });
    translation.t = asKey;
  });

  // F10 — navigation lives in the hook; openEditAsset drives the router-mounted modal
  it("openEditAsset navigates with modal=edit-asset and the asset id", () => {
    const assets = [activeAsset];
    const { result } = renderHook(() => useAssetTable(assets, "", false));
    act(() => result.current.openEditAsset("active"));
    expect(navigateMock).toHaveBeenCalledTimes(1);
    const arg = navigateMock.mock.calls[0]?.[0] as { search: (prev: object) => object };
    expect(arg.search({})).toEqual({ modal: "edit-asset", editAssetId: "active" });
  });

  // R7/R19 — filters out archived assets when showArchived is false
  it("filters out archived assets when showArchived is false", () => {
    const assets = [activeAsset, archivedAsset];
    const { result } = renderHook(() => useAssetTable(assets, "", false));
    expect(result.current.sortedAndFilteredAssets).toHaveLength(1);
    expect(result.current.sortedAndFilteredAssets[0]?.id).toBe("active");
  });

  // CSH-015 — the application's cash is listed with the other assets.
  // #1535 — what is searched and sorted is the class the table shows, not its code.
  it("searches and sorts by the class as the window writes it", () => {
    translation.t = (key: string) => FRENCH[key] ?? key;
    const stock = makeAsset({ id: "stock", name: "Zed", class: "Stocks" });
    const bond = makeAsset({ id: "bond", name: "Abc", class: "Bonds" });
    const assets = [bond, stock];
    const { result, rerender } = renderHook(({ term }) => useAssetTable(assets, term, false), {
      initialProps: { term: "" },
    });
    const shown = () => result.current.sortedAndFilteredAssets.map((asset) => asset.id);

    act(() => result.current.handleSort("class"));
    expect(shown()).toEqual(["stock", "bond"]);
    rerender({ term: "actions" });
    expect(shown()).toEqual(["stock"]);
    rerender({ term: "bonds" });
    expect(shown()).toEqual([]);
  });

  it("lists the system Cash Assets", () => {
    const cashAsset = makeAsset({
      id: "system-cash-eur",
      name: "Cash EUR",
      reference: "EUR",
      isin: null,
      class: "Cash",
      kind: "Cash",
    });
    const assets = [activeAsset, cashAsset];
    const { result } = renderHook(() => useAssetTable(assets, "", false));
    expect(result.current.sortedAndFilteredAssets.map((a) => a.id)).toContain("system-cash-eur");
  });

  // AST-039 — the other listings come from the core, keyed by asset; a failed read leaves
  // the table without them.
  it("reads the other listings of each asset from the core", async () => {
    const others = [
      {
        asset_id: "nasdaq",
        reference: "ASML",
        exchange: { code: "XNAS", label: "Nasdaq" },
        currency: "USD",
      },
    ];
    mockGetOtherListings.mockResolvedValue({
      status: "ok",
      data: [{ asset_id: "active", others }],
    });
    const assets = [activeAsset];
    const { result } = renderHook(() => useAssetTable(assets, "", false));
    await waitFor(() => expect(result.current.otherListings).toEqual({ active: others }));
  });

  it("shows no other listing and says so when the read fails", async () => {
    mockGetOtherListings.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });
    const assets = [activeAsset];
    const { result } = renderHook(() => useAssetTable(assets, "", false));
    await waitFor(() =>
      expect(showSnackbarMock).toHaveBeenCalledWith("error.DatabaseError", "error"),
    );
    expect(result.current.otherListings).toEqual({});
  });

  it("forgets the other listings once no asset is left", async () => {
    mockGetOtherListings.mockResolvedValue({
      status: "ok",
      data: [{ asset_id: "active", others: [] }],
    });
    const { result, rerender } = renderHook(
      ({ assets }: { assets: Asset[] }) => useAssetTable(assets, "", false),
      { initialProps: { assets: [activeAsset] } },
    );
    await waitFor(() => expect(result.current.otherListings).toEqual({ active: [] }));

    rerender({ assets: [] });

    await waitFor(() => expect(result.current.otherListings).toEqual({}));
  });

  // R19 — includes archived assets when showArchived is true
  it("includes archived assets when showArchived is true", () => {
    const assets = [activeAsset, archivedAsset];
    const { result } = renderHook(() => useAssetTable(assets, "", true));
    expect(result.current.sortedAndFilteredAssets).toHaveLength(2);
  });

  // R16 — fuzzy search applies on currently displayed assets only
  it("fuzzy search applies only to displayed assets (showArchived=false)", () => {
    const assets = [activeAsset, archivedAsset];
    const { result } = renderHook(() => useAssetTable(assets, "Bond", false));
    // "Bond Fund" is archived, not displayed when showArchived=false
    expect(result.current.sortedAndFilteredAssets).toHaveLength(0);
  });

  it("fuzzy search finds archived asset when showArchived=true", () => {
    const assets = [activeAsset, archivedAsset];
    const { result } = renderHook(() => useAssetTable(assets, "Bond", true));
    expect(result.current.sortedAndFilteredAssets).toHaveLength(1);
    expect(result.current.sortedAndFilteredAssets[0]?.id).toBe("archived");
  });

  // R7/R17 — sorted by name ascending by default
  it("sorts by name ascending by default", () => {
    const assets = [
      makeAsset({ id: "z", name: "Zoom", reference: "ZM" }),
      makeAsset({ id: "a", name: "Apple", reference: "AAPL" }),
    ];
    const { result } = renderHook(() => useAssetTable(assets, "", false));
    expect(result.current.sortedAndFilteredAssets[0]?.name).toBe("Apple");
    expect(result.current.sortedAndFilteredAssets[1]?.name).toBe("Zoom");
  });

  // R17 — toggles sort direction on second click of same column
  it("toggles sort direction on second click of same column", () => {
    const assets = [
      makeAsset({ id: "z", name: "Zoom", reference: "ZM" }),
      makeAsset({ id: "a", name: "Apple", reference: "AAPL" }),
    ];
    const { result } = renderHook(() => useAssetTable(assets, "", false));

    // first click: already asc by name (default), second click → desc
    act(() => result.current.handleSort("name"));
    expect(result.current.sortConfig.direction).toBe("desc");
    expect(result.current.sortedAndFilteredAssets[0]?.name).toBe("Zoom");
  });

  // AST-017 — every primary sort breaks ties by name ascending, independent of
  // the primary direction.
  it("breaks ties by name ascending on a primary sort, independent of direction", () => {
    const assets = [
      makeAsset({ id: "z", name: "Zoom", reference: "ZM", class: "Stocks" }),
      makeAsset({ id: "a", name: "Apple", reference: "AAPL", class: "Stocks" }),
      makeAsset({ id: "m", name: "Mango", reference: "MNG", class: "Bonds" }),
    ];
    const { result } = renderHook(() => useAssetTable(assets, "", false));

    // Primary sort by class ascending → bonds, then stocks with names A→Z.
    act(() => result.current.handleSort("class"));
    expect(result.current.sortConfig).toMatchObject({ key: "class", direction: "asc" });
    expect(result.current.sortedAndFilteredAssets.map((a) => a.name)).toEqual([
      "Mango",
      "Apple",
      "Zoom",
    ]);

    // Toggle to descending → stocks first, but names still A→Z within the tie.
    act(() => result.current.handleSort("class"));
    expect(result.current.sortConfig).toMatchObject({ key: "class", direction: "desc" });
    expect(result.current.sortedAndFilteredAssets.map((a) => a.name)).toEqual([
      "Apple",
      "Zoom",
      "Mango",
    ]);
  });

  // AST-017 — the alphabet of the window's language, whatever the case and the accents.
  it("#1606 sorts by name along the alphabet, whatever the case and the accents", () => {
    const assets = ["Zoom", "étoile", "apple", "Fonds", "Éclair"].map((name) =>
      makeAsset({ id: name, name, reference: name }),
    );
    const { result } = renderHook(() => useAssetTable(assets, "", false));
    const names = () => result.current.sortedAndFilteredAssets.map((a) => a.name);
    const alphabet = ["apple", "Éclair", "étoile", "Fonds", "Zoom"];

    expect(names()).toEqual(alphabet);
    act(() => result.current.handleSort("name"));
    expect(names()).toEqual(alphabet.toReversed());
  });

  // AST-007, AST-017 — the last price and the quantity held give an order too; an asset without
  // one comes last either way.
  it.each([
    ["last_price" as const, ["cheap", "dear", "none"], ["dear", "cheap", "none"]],
    ["quantity" as const, ["dear", "cheap", "none"], ["cheap", "dear", "none"]],
  ])("sorts by %s, the assets without one last", async (key, ascending, descending) => {
    const assets = ["none", "dear", "cheap"].map((id) => makeAsset({ id, name: id }));
    mockGetAssetList.mockResolvedValue({
      status: "ok",
      data: [
        makeListing("none"),
        makeListing("dear", { last_price: 900_000_000, quantity: "9" }),
        makeListing("cheap", { last_price: 10_000_000, quantity: "10.5" }),
      ],
    });
    const { result } = renderHook(() => useAssetTable(assets, "", false));
    await waitFor(() => expect(result.current.listings).not.toBeNull());
    const shown = () => result.current.sortedAndFilteredAssets.map((asset) => asset.id);

    act(() => result.current.handleSort(key));
    expect(shown()).toEqual(ascending);
    act(() => result.current.handleSort(key));
    expect(shown()).toEqual(descending);
  });

  // AST-017 — equal figures stay in the order of names, whatever the direction.
  it.each(["last_price" as const, "quantity" as const])(
    "breaks a tie of %s by name",
    async (key) => {
      const assets = ["zinc", "ardent", "more"].map((id) => makeAsset({ id, name: id }));
      const same = { last_price: 10_000_000, quantity: "1" };
      mockGetAssetList.mockResolvedValue({
        status: "ok",
        data: [
          makeListing("zinc", same),
          makeListing("ardent", same),
          makeListing("more", { last_price: 20_000_000, quantity: "2" }),
        ],
      });
      const { result } = renderHook(() => useAssetTable(assets, "", false));
      await waitFor(() => expect(result.current.listings).not.toBeNull());
      const shown = () => result.current.sortedAndFilteredAssets.map((asset) => asset.id);

      act(() => result.current.handleSort(key));
      expect(shown()).toEqual(["ardent", "zinc", "more"]);
      act(() => result.current.handleSort(key));
      expect(shown()).toEqual(["more", "ardent", "zinc"]);
    },
  );

  // AST-046 — the cash is held as any asset is, and the search applies to what is left.
  it("ast_s15 leaves out of the assets held the one that another profile holds", async () => {
    const assets = ["ardent", "cash", "elsewhere"].map((id) =>
      makeAsset({ id, name: id, reference: id }),
    );
    mockGetAssetList.mockResolvedValue({
      status: "ok",
      data: [
        makeListing("ardent", { quantity: "10" }),
        makeListing("cash", { quantity: "3420.15" }),
        makeListing("elsewhere", { last_price: 70_000_000 }),
      ],
    });
    const { result, rerender } = renderHook(
      ({ term }) => useAssetTable(assets, term, false, true),
      {
        initialProps: { term: "" },
      },
    );
    await waitFor(() => expect(result.current.listings).not.toBeNull());
    const shown = () => result.current.sortedAndFilteredAssets.map((asset) => asset.id);
    expect(shown()).toEqual(["ardent", "cash"]);
    rerender({ term: "ard" });
    expect(shown()).toEqual(["ardent"]);
    rerender({ term: "elsewhere" });
    expect(shown()).toEqual([]);
  });

  it("ast_s18 shows an archived asset held only when the archived ones are shown", async () => {
    const ardent = makeAsset({ id: "ardent", name: "Ardent", is_archived: true });
    const assets = [activeAsset, ardent];
    mockGetAssetList.mockResolvedValue({
      status: "ok",
      data: [makeListing("active"), makeListing("ardent", { quantity: "10" })],
    });
    const { result, rerender } = renderHook(
      ({ archived }) => useAssetTable(assets, "", archived, true),
      { initialProps: { archived: false } },
    );
    await waitFor(() => expect(result.current.listings).not.toBeNull());
    expect(result.current.sortedAndFilteredAssets).toEqual([]);
    rerender({ archived: true });
    expect(result.current.sortedAndFilteredAssets).toEqual([ardent]);
  });

  // AST-045 — what is told follows the prices, the transactions and the profile in use; while a
  // price fetch runs, its end is awaited (MKT-181).
  it("reads the prices and the quantities again when they may have changed", async () => {
    const assets = [activeAsset];
    renderHook(() => useAssetTable(assets, "", false));
    await waitFor(() => expect(mockGetAssetList).toHaveBeenCalledTimes(1));
    for (const type of ["AssetPriceUpdated", "TransactionUpdated", "ProfileUpdated"]) {
      await act(async () => tell(type));
    }
    expect(mockGetAssetList).toHaveBeenCalledTimes(4);

    const { priceFetch } = useAppStore.getState();
    useAppStore.setState({ priceFetch: { ...priceFetch, active: true } });
    await act(async () => tell("AssetPriceUpdated"));
    expect(mockGetAssetList).toHaveBeenCalledTimes(4);
    await act(async () => tell("AssetPriceFetchCompleted"));
    useAppStore.setState({ priceFetch });
    expect(mockGetAssetList).toHaveBeenCalledTimes(5);
  });
});
