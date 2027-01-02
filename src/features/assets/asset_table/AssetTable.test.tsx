import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Asset, AssetListings, AssetListLine } from "@/bindings";
import { AssetTable } from "./AssetTable";

const navigateMock = vi.fn();
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigateMock,
}));

// A stable `t`, as react-i18next gives: `useAssetTable`'s effect depends on it, and a new
// function each render would re-run it without end on an empty list.
const translation = vi.hoisted(() => ({
  t: (key: string) => key,
  i18n: { language: "en-US" },
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => translation,
}));

vi.mock("@/lib/logger", () => ({
  logger: { info: vi.fn(), error: vi.fn() },
}));

let mockOtherListings: AssetListings[] = [];
let mockListings: AssetListLine[] = [];
const getAssetListMock = vi.fn();
vi.mock("../gateway", () => ({
  assetGateway: {
    getOtherListings: async () => ({ status: "ok", data: mockOtherListings }),
    getAssetList: () => getAssetListMock(),
    subscribeToEvents: async () => () => {},
  },
}));

let mockAssets: Asset[] = [];
let mockFetchError: { key: string } | null = null;
const archiveAssetMock = vi.fn();
const unarchiveAssetMock = vi.fn();
const fetchAssetsMock = vi.fn();
vi.mock("../useAssets", () => ({
  useAssets: () => ({
    assets: mockAssets,
    loading: false,
    fetchError: mockFetchError,
    archiveAsset: archiveAssetMock,
    unarchiveAsset: unarchiveAssetMock,
    fetchAssets: fetchAssetsMock,
  }),
}));

const makeListing = (overrides: Partial<AssetListLine> = {}): AssetListLine => ({
  asset_id: "a1",
  last_price: null,
  last_price_date: null,
  price_outdated: false,
  quantity: null,
  held_in: [],
  ...overrides,
});

beforeEach(() => {
  mockListings = [];
  getAssetListMock.mockReset();
  getAssetListMock.mockImplementation(async () => ({ status: "ok", data: mockListings }));
});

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
  exchange: null,
  ...overrides,
});

const expectEditNavigation = (assetId: string) => {
  expect(navigateMock).toHaveBeenCalledTimes(1);
  const arg = navigateMock.mock.calls[0]?.[0] as { search: (prev: object) => object };
  expect(arg.search({})).toEqual({ modal: "edit-asset", editAssetId: assetId });
};

// AST-017 — a column's name sorts by it, from the keyboard too.
describe("AssetTable — sorting", () => {
  it.each(["asset.column_last_price", "asset.column_quantity"])("sorts by %s", async (column) => {
    mockAssets = [
      makeAsset({ id: "dear", name: "Ardent" }),
      makeAsset({ id: "cheap", name: "Zinc" }),
    ];
    mockListings = [
      makeListing({ asset_id: "dear", last_price: 9_000_000, quantity: "9" }),
      makeListing({ asset_id: "cheap", last_price: 1_000_000, quantity: "1" }),
    ];
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    await waitFor(() =>
      expect(document.getElementById("asset-quantity-dear")?.textContent).toBe("9"),
    );
    const header = screen.getByRole("button", { name: column });
    header.focus();
    await userEvent.keyboard("{Enter}");
    expect(header.closest("th")).toHaveAttribute("aria-sort", "ascending");
    const names = screen.getAllByText(/^(Ardent|Zinc)$/).map((name) => name.textContent);
    expect(names).toEqual(["Zinc", "Ardent"]);
  });
});

describe("AssetTable — the label beside the name", () => {
  // AST-019, CSH-015 — an archived asset and the application's cash say so by their name.
  it.each([
    [makeAsset({ is_archived: true }), "Appleasset.badge_archived"],
    [makeAsset({ name: "Cash EUR", kind: "Cash" }), "Cash EURasset.badge_managed"],
    [makeAsset(), "Apple"],
  ])("tells it in the name's cell", (asset, cell) => {
    mockAssets = [asset];
    render(<AssetTable searchTerm="" showArchived={true} heldOnly={false} />);
    expect(screen.getByRole("cell", { name: new RegExp(`^${asset.name}`) }).textContent).toBe(cell);
  });
});

// AST-045 — what the list tells of each asset beside its own fields.
describe("AssetTable — the last price and the quantity held", () => {
  beforeEach(() => {
    mockAssets = [makeAsset()];
    mockOtherListings = [];
  });
  const cell = (id: string) => document.getElementById(id);

  it("shows the last price in the asset's currency, and when it is outdated", async () => {
    mockListings = [
      makeListing({
        last_price: 181_200_000,
        last_price_date: "2024-06-03",
        price_outdated: true,
      }),
    ];
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    await waitFor(() => expect(cell("asset-last-price-a1")).toHaveTextContent(/181[.,]20\s?USD$/));
    expect(cell("asset-price-outdated-a1")).toHaveTextContent("mkt.outdated.row_label");
  });

  it("shows a dash for an asset with no price that no account holds", async () => {
    mockListings = [makeListing()];
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    await waitFor(() => expect(cell("asset-quantity-a1")?.textContent).toBe("—"));
    expect(cell("asset-last-price-a1")?.textContent).toBe("— USD");
    expect(cell("asset-price-outdated-a1")).toBeNull();
    expect(cell("asset-held-in-a1")).toBeNull();
  });

  it("names the accounts that hold the asset on hover and to a screen reader", async () => {
    mockListings = [
      makeListing({
        quantity: "26.5",
        held_in: [
          { account_name: "Bank", quantity: "6.5" },
          { account_name: "PEA", quantity: "20" },
        ],
      }),
    ];
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    await waitFor(() => expect(cell("asset-held-in-a1")).not.toBeNull());
    const told = cell("asset-held-in-a1")?.textContent;
    expect(told).toBe("asset.held_in\nasset.held_in");
    expect(cell("asset-held-in-a1")?.parentElement).toHaveAttribute("title", told);
  });

  // AST-015 — a failed read of them is told like the list's own, with its Retry.
  it("shows the error and Retry when they cannot be read", async () => {
    getAssetListMock.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    expect(await screen.findByText("asset.error_load")).toBeInTheDocument();
    expect(document.getElementById("asset-retry")).not.toBeNull();
  });
});

// AST-046 — only the assets held.
describe("AssetTable — only the assets held", () => {
  beforeEach(() => {
    mockAssets = [makeAsset()];
    mockOtherListings = [];
  });

  it("ast_s17 says that none is held, not that there is no asset", async () => {
    mockListings = [makeListing()];
    render(<AssetTable searchTerm="" showArchived={false} heldOnly />);
    expect(await screen.findByText("asset.none_held")).toBeInTheDocument();
    expect(screen.queryByText("asset.empty")).not.toBeInTheDocument();
  });

  it("says nothing of it before the quantities are read", () => {
    getAssetListMock.mockReturnValue(new Promise(() => {}));
    render(<AssetTable searchTerm="" showArchived={false} heldOnly />);
    expect(screen.getByText("asset.loading")).toBeInTheDocument();
    expect(screen.queryByText("asset.none_held")).not.toBeInTheDocument();
  });
});

describe("AssetTable — router-driven edit", () => {
  beforeEach(() => {
    navigateMock.mockClear();
    mockAssets = [makeAsset()];
    mockOtherListings = [];
  });

  it("edit button opens the edit-asset modal via URL params", () => {
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    fireEvent.click(screen.getByRole("button", { name: "asset.action_edit" }));
    expectEditNavigation("a1");
  });

  it("double-clicking a row opens the edit-asset modal via URL params", () => {
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    const row = screen.getByText("Apple").closest("tr");
    if (!row) throw new Error("expected an asset row");
    fireEvent.doubleClick(row);
    expectEditNavigation("a1");
  });

  it("does not open edit on double-click for an archived row", () => {
    mockAssets = [makeAsset({ is_archived: true })];
    render(<AssetTable searchTerm="" showArchived={true} heldOnly={false} />);
    const row = screen.getByText("Apple").closest("tr");
    if (!row) throw new Error("expected an asset row");
    fireEvent.doubleClick(row);
    expect(navigateMock).not.toHaveBeenCalled();
  });

  it("pressing Enter on a row opens the edit-asset modal via URL params", () => {
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    const row = screen.getByText("Apple").closest("tr");
    if (!row) throw new Error("expected an asset row");
    fireEvent.keyDown(row, { key: "Enter" });
    expectEditNavigation("a1");
  });

  it("Enter bubbling from the row's edit button does not double-open the modal", () => {
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    fireEvent.keyDown(screen.getByRole("button", { name: "asset.action_edit" }), { key: "Enter" });
    expect(navigateMock).not.toHaveBeenCalled();
  });
});

// MKT-070 — a row opens its asset's prices, an archived one's too.
describe("AssetTable — an asset's prices", () => {
  beforeEach(() => {
    navigateMock.mockClear();
  });

  it.each([false, true])("asks for the row's asset (archived: %s)", (is_archived) => {
    mockAssets = [makeAsset({ is_archived })];
    render(<AssetTable searchTerm="" showArchived heldOnly={false} />);
    fireEvent.click(screen.getByRole("button", { name: "asset.action_prices" }));
    const arg = navigateMock.mock.calls.at(-1)?.[0] as { search: (prev: object) => object };
    expect(arg.search({})).toEqual({ modal: "asset-prices", pricesAssetId: "a1" });
  });
});

describe("AssetTable — the class", () => {
  it("shows the class through the translations", () => {
    mockAssets = [makeAsset()];
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    expect(screen.getByText("asset.class.Stocks")).toBeInTheDocument();
  });
});

describe("AssetTable — kinds", () => {
  beforeEach(() => {
    navigateMock.mockClear();
    mockOtherListings = [];
  });

  // CSH-015 — the application's cash shows as such and offers no action, by click or key.
  it("shows a cash row as managed by the application, with no action", () => {
    mockAssets = [
      makeAsset({ id: "system-cash-eur", name: "Cash EUR", kind: "Cash", class: "Cash" }),
    ];
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);

    expect(document.getElementById("asset-badge-system-cash-eur")).not.toBeNull();
    expect(document.getElementById("action-edit-asset-system-cash-eur")).toBeNull();
    expect(document.getElementById("action-prices-asset-system-cash-eur")).toBeNull();
    expect(document.getElementById("action-archive-asset-system-cash-eur")).toBeNull();

    const row = document.getElementById("asset-row-system-cash-eur") as HTMLElement;
    fireEvent.doubleClick(row);
    fireEvent.keyDown(row, { key: "Enter" });
    expect(navigateMock).not.toHaveBeenCalled();
  });

  // window.md § assets-list — an asset whose instrument has other listings says so beside its name; an asset
  // alone says nothing.
  it("says beside the name what else an instrument is held as", async () => {
    mockAssets = [makeAsset({ id: "ams", kind: "Listed" }), makeAsset({ id: "alone" })];
    mockOtherListings = [
      {
        asset_id: "ams",
        others: [
          {
            asset_id: "nas",
            reference: "ASML",
            exchange: { code: "XNAS", label: "Nasdaq" },
            currency: "USD",
          },
          { asset_id: "otc", reference: "ASMLF", exchange: null, currency: "USD" },
        ],
      },
    ];
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);

    await waitFor(() => expect(document.getElementById("asset-also-held-ams")).not.toBeNull());
    const line = document.getElementById("asset-also-held-ams");
    expect(line?.getAttribute("title")).toBe("ASML · Nasdaq · USD\nASMLF · USD");
    expect(document.getElementById("asset-also-held-alone")).toBeNull();
  });
});

// AST-015 (#446) — a first read that fails shows the error and Retry, never the empty state.
describe("AssetTable — a failed first read (AST-015)", () => {
  beforeEach(() => {
    mockAssets = [];
    mockOtherListings = [];
    fetchAssetsMock.mockClear();
  });
  afterEach(() => {
    mockFetchError = null;
  });

  it("shows the error and Retry instead of the empty state", () => {
    mockFetchError = { key: "error.DatabaseError" };
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    expect(screen.getByText("asset.error_load")).toBeInTheDocument();
    expect(screen.queryByText("asset.empty")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "action.retry" }));
    expect(fetchAssetsMock).toHaveBeenCalledTimes(1);
  });
});

// AST-014 (#446) — a refused archive or unarchive keeps its dialog open and is told inside
// it; a success closes it.
describe("AssetTable — archive and unarchive refused (AST-014)", () => {
  beforeEach(() => {
    mockOtherListings = [];
    archiveAssetMock.mockReset();
    unarchiveAssetMock.mockReset();
  });

  // #1199 — a double click on the confirmation archives once.
  it("archives once for a double click on its confirmation", () => {
    mockAssets = [makeAsset()];
    archiveAssetMock.mockReturnValue(new Promise(() => {}));
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    fireEvent.click(document.querySelector("#action-archive-asset-a1") as Element);
    fireEvent.click(document.querySelector("#confirm-archive-asset") as Element);
    fireEvent.click(document.querySelector("#confirm-archive-asset") as Element);
    expect(archiveAssetMock).toHaveBeenCalledTimes(1);
  });

  it("keeps the archive dialog open with the refusal inside it", async () => {
    mockAssets = [makeAsset()];
    archiveAssetMock.mockResolvedValue({ error: { key: "error.DatabaseError" } });
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    fireEvent.click(document.querySelector("#action-archive-asset-a1") as Element);
    fireEvent.click(document.querySelector("#confirm-archive-asset") as Element);
    await waitFor(() =>
      expect(document.querySelector("#confirm-archive-asset-error")?.textContent).toBe(
        "error.DatabaseError",
      ),
    );
    expect(document.querySelector("#confirm-archive-asset-dialog")).not.toBeNull();
  });

  it("keeps the unarchive dialog open with the refusal inside it", async () => {
    mockAssets = [makeAsset({ is_archived: true })];
    unarchiveAssetMock.mockResolvedValue({ error: { key: "error.DatabaseError" } });
    render(<AssetTable searchTerm="" showArchived heldOnly={false} />);
    fireEvent.click(document.querySelector("#action-unarchive-asset-a1") as Element);
    fireEvent.click(document.querySelector("#confirm-unarchive-asset") as Element);
    await waitFor(() =>
      expect(document.querySelector("#confirm-unarchive-asset-error")?.textContent).toBe(
        "error.DatabaseError",
      ),
    );
    expect(document.querySelector("#confirm-unarchive-asset-dialog")).not.toBeNull();
  });

  it("closes the archive dialog once the archive succeeds", async () => {
    mockAssets = [makeAsset()];
    archiveAssetMock.mockResolvedValue({ error: null });
    render(<AssetTable searchTerm="" showArchived={false} heldOnly={false} />);
    fireEvent.click(document.querySelector("#action-archive-asset-a1") as Element);
    fireEvent.click(document.querySelector("#confirm-archive-asset") as Element);
    await waitFor(() => expect(document.querySelector("#confirm-archive-asset-dialog")).toBeNull());
    expect(archiveAssetMock).toHaveBeenCalledWith("a1");
  });
});
