import { beforeEach, describe, expect, it, vi } from "vitest";

const mockDebug = vi.hoisted(() => vi.fn());
const mockShow = vi.hoisted(() => vi.fn());

// Snackbar + i18n are used by the AssetPriceFetchCompleted handler (MKT-145).
vi.mock("../ui/components/snackbar/snackbarStore", () => ({
  useSnackbarStore: { getState: () => ({ show: mockShow }) },
}));
vi.mock("i18next", () => ({
  default: {
    t: (key: string, vars?: Record<string, unknown>) => `${key}:${JSON.stringify(vars ?? {})}`,
  },
}));

// Mock all gateways that store.ts imports so the module loads cleanly in tests
vi.mock("../features/accounts/gateway", () => ({
  accountGateway: { getAccounts: vi.fn().mockResolvedValue({ status: "ok", data: [] }) },
}));

vi.mock("../features/assets/gateway", () => ({
  assetGateway: {
    getAssetsWithArchived: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
  },
}));

vi.mock("../features/categories/gateway", () => ({
  categoryGateway: { getCategories: vi.fn().mockResolvedValue({ status: "ok", data: [] }) },
}));

const mockGetCapabilities = vi.hoisted(() =>
  vi.fn().mockResolvedValue({ external_provider: true }),
);
const mockGetReferenceCurrency = vi.hoisted(() =>
  vi.fn().mockResolvedValue({ status: "ok", data: { currency: "CHF", choices: ["CHF", "EUR"] } }),
);
const mockGetDemoState = vi.hoisted(() =>
  vi.fn().mockResolvedValue({ available: true, open: false, date: "2026-06-30" }),
);
const mockGetFirstSteps = vi.hoisted(() =>
  vi.fn().mockResolvedValue({ account: false, holdings: false, prices: false, backup: null }),
);
vi.mock("../features/shell/gateway", () => ({
  getCapabilities: mockGetCapabilities,
  getReferenceCurrency: mockGetReferenceCurrency,
  getDemoState: mockGetDemoState,
  getFirstSteps: mockGetFirstSteps,
}));

vi.mock("./logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), debug: mockDebug },
}));

// Capture the events.event.listen callback so tests can fire synthetic events
type UnpricedAssetFixture = {
  asset_id: string;
  name: string;
  reference: string;
  isin: string | null;
  currency: string;
  last_price: number | null;
  last_price_date: string | null;
};
type CapturedEvent = {
  payload: {
    type: string;
    ok?: number;
    skipped?: number;
    unpriced?: UnpricedAssetFixture[];
    done?: number;
    total?: number;
  };
};
let capturedEventListener: ((event: CapturedEvent) => void) | null = null;

vi.mock("../bindings", () => ({
  events: {
    event: {
      listen: vi.fn((cb: (event: CapturedEvent) => void) => {
        capturedEventListener = cb;
        return Promise.resolve(() => {});
      }),
    },
  },
}));

vi.mock("@tauri-apps/api/app", () => ({
  getName: vi.fn().mockResolvedValue("Folioneer"),
  getVersion: vi.fn().mockResolvedValue("0.0.0"),
}));

const { firstStepsProgress, otherAccounts, useAppStore } = await import("./store");

describe("store — locallyHandledEvents (FXR-037)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    capturedEventListener = null;
    // Reset store to un-initialized so init() runs fresh
    useAppStore.setState({ isInitialized: false });
  });

  // FXR-037 — CurrencyRateUpdated must be in locallyHandledEvents so it does NOT
  // trigger a global re-fetch AND does not emit an "unhandled event" debug log.
  // The test fires the event and asserts debug was NOT called (if it were truly
  // unhandled, logger.debug("[store] unhandled event", ...) would fire).
  it("FXR-037 — CurrencyRateUpdated is listed as locally handled (no debug log emitted)", async () => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));

    capturedEventListener?.({ payload: { type: "CurrencyRateUpdated" } });

    // If CurrencyRateUpdated is NOT in locallyHandledEvents, store.ts will call
    // logger.debug("[store] unhandled event", ...) — that is the failure signal.
    expect(mockDebug).not.toHaveBeenCalledWith(
      "[store] unhandled event",
      expect.objectContaining({ type: "CurrencyRateUpdated" }),
    );

    cleanup();
  });

  // Tighter assertion: CurrencyRateUpdated must not trigger any global gateway call
  it("FXR-037 — CurrencyRateUpdated does not trigger fetchAssets / fetchAccounts / fetchCategories", async () => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));

    const { assetGateway } = await import("../features/assets/gateway");
    const { accountGateway } = await import("../features/accounts/gateway");
    const { categoryGateway } = await import("../features/categories/gateway");

    const assetCallsBefore = vi.mocked(assetGateway.getAssetsWithArchived).mock.calls.length;
    const accountCallsBefore = vi.mocked(accountGateway.getAccounts).mock.calls.length;
    const categoryCallsBefore = vi.mocked(categoryGateway.getCategories).mock.calls.length;

    capturedEventListener?.({ payload: { type: "CurrencyRateUpdated" } });

    expect(vi.mocked(assetGateway.getAssetsWithArchived).mock.calls.length).toBe(assetCallsBefore);
    expect(vi.mocked(accountGateway.getAccounts).mock.calls.length).toBe(accountCallsBefore);
    expect(vi.mocked(categoryGateway.getCategories).mock.calls.length).toBe(categoryCallsBefore);

    cleanup();
  });

  // HNO-043 / FXR-056 — the events raised by note and pair writes are
  // handled by their own views; the global store must neither re-fetch nor log them as
  // unhandled.
  it.each([
    "HoldingNoteUpdated",
    "CurrencyPairUpdated",
  ])("%s is listed as locally handled (no debug log emitted)", async (type) => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));

    capturedEventListener?.({ payload: { type } });

    expect(mockDebug).not.toHaveBeenCalledWith(
      "[store] unhandled event",
      expect.objectContaining({ type }),
    );

    cleanup();
  });

  // Sanity: AssetUpdated still triggers fetchAssets (regression guard)
  it("AssetUpdated still triggers fetchAssets (regression guard for FXR-037 scope)", async () => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));

    const { assetGateway } = await import("../features/assets/gateway");
    const callsBefore = vi.mocked(assetGateway.getAssetsWithArchived).mock.calls.length;

    capturedEventListener?.({ payload: { type: "AssetUpdated" } });

    expect(vi.mocked(assetGateway.getAssetsWithArchived).mock.calls.length).toBeGreaterThan(
      callsBefore,
    );

    cleanup();
  });
});

describe("store — AssetPriceFetchCompleted snackbar (MKT-145)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    capturedEventListener = null;
    useAppStore.setState({ isInitialized: false });
  });

  it("stays silent when nothing was skipped (success)", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 5, skipped: 0, unpriced: [] },
    });

    expect(mockShow).not.toHaveBeenCalled();
    cleanup();
  });

  it("shows an error snackbar when every asset was skipped (ok == 0)", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 0, skipped: 3, unpriced: [] },
    });

    expect(mockShow).toHaveBeenCalledTimes(1);
    expect(mockShow).toHaveBeenCalledWith(
      expect.stringMatching(/mkt\.fetch_completed_failed.*"skipped":3/),
      "error",
    );
    cleanup();
  });

  it("shows an info snackbar on partial success (ok > 0 and skipped > 0)", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 2, skipped: 1, unpriced: [] },
    });

    expect(mockShow).toHaveBeenCalledTimes(1);
    expect(mockShow).toHaveBeenCalledWith(
      expect.stringMatching(/mkt\.fetch_completed_partial.*"ok":2.*"skipped":1/),
      "info",
    );
    cleanup();
  });
});

// ---------------------------------------------------------------------------
// MKT-172 / MKT-173 — unpricedAssets store slice and snackbar suppression
// ---------------------------------------------------------------------------

const makeUnpricedAsset = (id: string): UnpricedAssetFixture => ({
  asset_id: id,
  name: `Asset ${id}`,
  reference: `REF-${id}`,
  isin: null,
  currency: "EUR",
  last_price: null,
  last_price_date: null,
});

describe("store — unpricedAssets slice (MKT-172)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    capturedEventListener = null;
    useAppStore.setState({ isInitialized: false });
  });

  // MKT-172 — when payload.unpriced is non-empty, the store stashes it in the
  // unpricedAssets slice so UnpricedPricesModalMount can open the modal.
  it("stashes the unpriced list into the unpricedAssets store slice when non-empty (MKT-172)", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    const unpriced = [makeUnpricedAsset("asset-1"), makeUnpricedAsset("asset-2")];
    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 0, skipped: 2, unpriced },
    });

    const state = useAppStore.getState();
    // The implementation must expose unpricedAssets on the store state.
    expect(state.unpricedAssets).toEqual(unpriced);

    cleanup();
  });

  // MKT-172 — when unpriced is empty, the slice remains empty (or is cleared).
  it("does not stash anything when unpriced list is empty (no modal needed)", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 5, skipped: 0, unpriced: [] },
    });

    const unpricedAssets = useAppStore.getState().unpricedAssets;
    // Slice must be empty.
    expect(unpricedAssets).toHaveLength(0);

    cleanup();
  });
});

describe("store — MKT-145 snackbar suppression when unpriced non-empty (MKT-173)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    capturedEventListener = null;
    useAppStore.setState({ isInitialized: false });
  });

  // MKT-173 — when unpriced is non-empty, the modal supersedes the snackbar:
  // the MKT-145 snackbar must NOT be shown even though skipped > 0.
  it("suppresses the MKT-145 snackbar when unpriced list is non-empty (MKT-173)", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    const unpriced = [makeUnpricedAsset("asset-1")];
    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 0, skipped: 1, unpriced },
    });

    // The modal supersedes the snackbar — no snackbar call allowed.
    expect(mockShow).not.toHaveBeenCalled();

    cleanup();
  });

  it("suppresses the snackbar on partial success when unpriced is non-empty (MKT-173)", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    const unpriced = [makeUnpricedAsset("asset-1")];
    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 3, skipped: 1, unpriced },
    });

    expect(mockShow).not.toHaveBeenCalled();

    cleanup();
  });

  // When unpriced is empty, the snackbar still fires as before (regression guard).
  it("still shows the snackbar when unpriced is empty and skipped > 0 (MKT-145 regression guard)", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 0, skipped: 2, unpriced: [] },
    });

    expect(mockShow).toHaveBeenCalledTimes(1);

    cleanup();
  });
});

describe("store — unpricedAssets dismiss / clear action (MKT-177)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    capturedEventListener = null;
    useAppStore.setState({ isInitialized: false });
  });

  // MKT-177 — after the modal is dismissed (all rows resolved or skipped),
  // a dismiss action empties the unpricedAssets slice.
  it("clearUnpricedAssets action empties the slice (MKT-177)", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    // First stash some assets.
    capturedEventListener?.({
      payload: {
        type: "AssetPriceFetchCompleted",
        ok: 0,
        skipped: 1,
        unpriced: [makeUnpricedAsset("asset-1")],
      },
    });

    // Verify they are stashed.
    expect(useAppStore.getState().unpricedAssets).toHaveLength(1);

    // Call the dismiss/clear action.
    useAppStore.getState().clearUnpricedAssets();

    // Slice must now be empty.
    expect(useAppStore.getState().unpricedAssets).toHaveLength(0);

    cleanup();
  });
});

// ---------------------------------------------------------------------------
// SyncCompleted — SYN-064/D10: a bare marker event; the frontend treats it as
// a global refresh (accounts, assets, categories — the store's cached slices)
// rather than reading a payload, since the run's outcome is re-read via
// get_sync_status separately (SyncSection/SyncIndicator own that read).
// ---------------------------------------------------------------------------

describe("store — SyncCompleted global refresh (SYN-064)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    capturedEventListener = null;
    useAppStore.setState({ isInitialized: false });
  });

  it("triggers a global refresh of assets, categories and accounts on SyncCompleted", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    const { assetGateway } = await import("../features/assets/gateway");
    const { accountGateway } = await import("../features/accounts/gateway");
    const { categoryGateway } = await import("../features/categories/gateway");

    const assetCallsBefore = vi.mocked(assetGateway.getAssetsWithArchived).mock.calls.length;
    const accountCallsBefore = vi.mocked(accountGateway.getAccounts).mock.calls.length;
    const categoryCallsBefore = vi.mocked(categoryGateway.getCategories).mock.calls.length;

    capturedEventListener?.({ payload: { type: "SyncCompleted" } });

    expect(vi.mocked(assetGateway.getAssetsWithArchived).mock.calls.length).toBeGreaterThan(
      assetCallsBefore,
    );
    expect(vi.mocked(accountGateway.getAccounts).mock.calls.length).toBeGreaterThan(
      accountCallsBefore,
    );
    expect(vi.mocked(categoryGateway.getCategories).mock.calls.length).toBeGreaterThan(
      categoryCallsBefore,
    );

    cleanup();
  });

  // Regression guard for the eventMap fallback: today SyncCompleted is not
  // wired, so it falls into "unhandled event" — this must stop being true.
  it("does not log an unhandled-event warning for SyncCompleted", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(capturedEventListener).not.toBeNull());

    capturedEventListener?.({ payload: { type: "SyncCompleted" } });

    expect(mockDebug).not.toHaveBeenCalledWith(
      "[store] unhandled event",
      expect.objectContaining({ type: "SyncCompleted" }),
    );

    cleanup();
  });
});

describe("store — price-fetch progress (MKT-180)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    capturedEventListener = null;
    useAppStore.setState({
      isInitialized: false,
      priceFetch: { active: false, done: 0, total: 0 },
    });
  });

  it("tracks AssetPriceFetchProgress into the priceFetch slice (MKT-180)", async () => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));

    capturedEventListener?.({ payload: { type: "AssetPriceFetchProgress", done: 0, total: 5 } });
    expect(useAppStore.getState().priceFetch).toEqual({ active: true, done: 0, total: 5 });

    capturedEventListener?.({ payload: { type: "AssetPriceFetchProgress", done: 3, total: 5 } });
    expect(useAppStore.getState().priceFetch).toEqual({ active: true, done: 3, total: 5 });

    cleanup();
  });

  it("clears the slice on AssetPriceFetchCompleted (MKT-180)", async () => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));

    capturedEventListener?.({ payload: { type: "AssetPriceFetchProgress", done: 2, total: 2 } });
    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 2, skipped: 0, unpriced: [] },
    });
    expect(useAppStore.getState().priceFetch).toEqual({ active: false, done: 0, total: 0 });

    cleanup();
  });
});

describe("store — the build's capabilities (MKT-211)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ isInitialized: false, hasExternalProvider: true });
  });

  // MKT-211 — init reads the answer before the application counts as initialised, so
  // no screen is drawn from the default.
  it("holds the build's answer once initialised", async () => {
    mockGetCapabilities.mockResolvedValueOnce({
      external_provider: false,
      distribution_channel: null,
    });

    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(useAppStore.getState().isInitialized).toBe(true));

    expect(useAppStore.getState().hasExternalProvider).toBe(false);
    cleanup();
  });
  // MKT-212 — a failed read offers nothing that could not run.
  it("has no External provider at launch when the answer cannot be read", async () => {
    useAppStore.setState(useAppStore.getInitialState());
    mockGetCapabilities.mockRejectedValueOnce(new Error("gone"));

    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(useAppStore.getState().isInitialized).toBe(true));

    expect(useAppStore.getState().hasExternalProvider).toBe(false);
    cleanup();
  });
  // MKT-211 — the interface asks again when the choice changes.
  it("follows the choice when asked again", async () => {
    useAppStore.setState({ hasExternalProvider: false });
    mockGetCapabilities.mockResolvedValueOnce({
      external_provider: true,
      distribution_channel: null,
    });

    await useAppStore.getState().refreshExternalProvider();

    expect(useAppStore.getState().hasExternalProvider).toBe(true);
  });
  it("offers no fetch when the answer cannot be read again, and leaves the channel", async () => {
    useAppStore.setState({ hasExternalProvider: true, distributionChannel: "private" });
    mockGetCapabilities.mockRejectedValueOnce(new Error("gone"));

    await useAppStore.getState().refreshExternalProvider();

    expect(useAppStore.getState().hasExternalProvider).toBe(false);
    expect(useAppStore.getState().distributionChannel).toBe("private");
  });
  // FXR-128 — the reference currency is read at launch, for the forms to preselect.
  it("holds the reference currency once initialised", async () => {
    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(useAppStore.getState().isInitialized).toBe(true));

    expect(useAppStore.getState().referenceCurrency).toBe("CHF");
    cleanup();
  });
  // UPD-030 — the channel the build belongs to is held for the version display.
  it("holds the build's channel once initialised", async () => {
    mockGetCapabilities.mockResolvedValueOnce({
      external_provider: true,
      distribution_channel: "private",
    });

    const cleanup = useAppStore.getState().init();
    await vi.waitFor(() => expect(useAppStore.getState().isInitialized).toBe(true));

    expect(useAppStore.getState().distributionChannel).toBe("private");
    cleanup();
  });
});

describe("otherAccounts (TRF-050, TRF-051)", () => {
  it("lists the portfolio's accounts but the one named", () => {
    const accounts = [{ id: "a" }, { id: "b" }, { id: "c" }] as never;
    expect(otherAccounts(accounts, "b").map((a) => a.id)).toEqual(["a", "c"]);
    expect(otherAccounts([{ id: "a" }] as never, "a")).toEqual([]);
  });
});

// F29 (#812) — a re-read keeps the listed assets on screen: the loading state shows for
// the first read and for a Retry after a failed read.
describe("store — fetchAssets loading state (F29)", () => {
  it("shows the loading state for the first read only", async () => {
    const { assetGateway } = await import("../features/assets/gateway");
    const listed = [{ id: "a1" }];
    useAppStore.setState({
      assets: [],
      assetsError: null,
      assetsRead: false,
      isLoadingAssets: false,
    });

    let answer!: (value: unknown) => void;
    vi.mocked(assetGateway.getAssetsWithArchived).mockReturnValueOnce(
      new Promise((resolve) => {
        answer = resolve;
      }) as never,
    );
    const first = useAppStore.getState().fetchAssets();
    expect(useAppStore.getState().isLoadingAssets).toBe(true);
    answer({ status: "ok", data: listed });
    await first;

    vi.mocked(assetGateway.getAssetsWithArchived).mockReturnValueOnce(
      new Promise(() => {}) as never,
    );
    void useAppStore.getState().fetchAssets();
    expect(useAppStore.getState().isLoadingAssets).toBe(false);
    expect(useAppStore.getState().assets).toEqual(listed);
  });

  it("keeps an empty list on screen when it is read again", async () => {
    const { assetGateway } = await import("../features/assets/gateway");
    useAppStore.setState({
      assets: [],
      assetsError: null,
      assetsRead: true,
      isLoadingAssets: false,
    });
    vi.mocked(assetGateway.getAssetsWithArchived).mockReturnValueOnce(
      new Promise(() => {}) as never,
    );
    void useAppStore.getState().fetchAssets();
    expect(useAppStore.getState().isLoadingAssets).toBe(false);
  });

  it("shows the loading state for a Retry after a failed read", async () => {
    const { assetGateway } = await import("../features/assets/gateway");
    useAppStore.setState({
      assetsError: "error.DatabaseError",
      assetsRead: true,
      isLoadingAssets: false,
    });
    vi.mocked(assetGateway.getAssetsWithArchived).mockReturnValueOnce(
      new Promise(() => {}) as never,
    );
    void useAppStore.getState().fetchAssets();
    expect(useAppStore.getState().isLoadingAssets).toBe(true);
  });
});

describe("store — the demo (DEM-016, DEM-018)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    capturedEventListener = null;
    useAppStore.setState({ isInitialized: false, demo: { available: false, open: false } });
  });

  // DEM-018 — the launch reads whether a demo is available; DEM-015 — it starts outside it.
  it("reads the demo's state at launch", async () => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));
    expect(useAppStore.getState().demo).toEqual({ available: true, open: false });
    cleanup();
  });

  // DEM-016 — opening or leaving the demo changes the portfolio read: every slice is re-read.
  it.each([
    "DemoOpened",
    "DemoLeft",
  ])("%s re-reads the demo's state and every slice", async (type) => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));
    const { assetGateway } = await import("../features/assets/gateway");
    const { accountGateway } = await import("../features/accounts/gateway");
    const { categoryGateway } = await import("../features/categories/gateway");
    vi.mocked(assetGateway.getAssetsWithArchived).mockClear();
    vi.mocked(accountGateway.getAccounts).mockClear();
    vi.mocked(categoryGateway.getCategories).mockClear();
    mockGetReferenceCurrency.mockClear();
    mockGetDemoState.mockResolvedValueOnce({
      available: true,
      open: type === "DemoOpened",
      date: "2026-06-30",
    });

    capturedEventListener?.({ payload: { type } });
    await new Promise((r) => setTimeout(r, 0));

    expect(useAppStore.getState().demo.open).toBe(type === "DemoOpened");
    expect(assetGateway.getAssetsWithArchived).toHaveBeenCalledTimes(1);
    expect(accountGateway.getAccounts).toHaveBeenCalledTimes(1);
    expect(categoryGateway.getCategories).toHaveBeenCalledTimes(1);
    expect(mockGetReferenceCurrency).toHaveBeenCalledTimes(1);
    cleanup();
  });

  // DEM-011, ACC-041B-E1 — a new portfolio country (here, or synced) re-reads whether a demo is
  // offered.
  it.each([
    "PortfolioCountryUpdated",
    "SyncCompleted",
  ])("%s re-reads the demo's state", async (type) => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));
    mockGetDemoState.mockResolvedValueOnce({ available: false, open: false, date: "2026-06-30" });

    capturedEventListener?.({ payload: { type } });
    await new Promise((r) => setTimeout(r, 0));

    expect(useAppStore.getState().demo.available).toBe(false);
    cleanup();
  });

  // DEM-018 — a failed read offers no demo and keeps the user's portfolio shown.
  it("keeps the last state when the read fails", async () => {
    mockGetDemoState.mockRejectedValueOnce(new Error("ipc down"));
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));
    expect(useAppStore.getState().demo).toEqual({ available: false, open: false });
    cleanup();
  });
});

describe("store — the first steps (FST-010, FST-020, #1030)", () => {
  /** The drawer's entry and its count, or null while it is not in the drawer. */
  const entry = () => {
    const state = useAppStore.getState();
    return state.firstStepsInMenu && state.firstSteps ? firstStepsProgress(state.firstSteps) : null;
  };

  beforeEach(() => {
    vi.clearAllMocks();
    capturedEventListener = null;
    localStorage.clear();
    useAppStore.setState({ isInitialized: false, firstSteps: null, firstStepsInMenu: true });
  });

  const steps = (account: boolean, holdings: boolean, prices: boolean) => ({
    account,
    holdings,
    prices,
    backup: null,
  });

  // FST-014 — the backup step counts once the core reports it.
  it("counts the steps reported", () => {
    expect(firstStepsProgress(steps(true, false, false))).toEqual({ done: 1, total: 3 });
    expect(firstStepsProgress({ ...steps(true, true, true), backup: false })).toEqual({
      done: 3,
      total: 4,
    });
  });

  // FST-011-E1 — a new portfolio: the entry shows 0/3.
  it("reads the steps at start and shows the entry with its count", async () => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));
    expect(entry()).toEqual({ done: 0, total: 3 });
    cleanup();
  });

  // FST-020 — each change that can move a step reads them again.
  it.each([
    "AccountUpdated",
    "TransactionUpdated",
    "AssetPriceUpdated",
    "ProfileUpdated",
    "SyncCompleted",
  ])("%s reads the steps again", async (type) => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));
    mockGetFirstSteps.mockResolvedValueOnce(steps(true, false, false));

    capturedEventListener?.({ payload: { type } });
    await new Promise((r) => setTimeout(r, 0));

    expect(useAppStore.getState().firstSteps?.account).toBe(true);
    cleanup();
  });

  // FST-020-E1 — the only account removed: its step is to do again.
  it("shows a step done to do again once the portfolio no longer meets it", async () => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));
    mockGetFirstSteps.mockResolvedValueOnce(steps(true, false, false));
    capturedEventListener?.({ payload: { type: "AccountUpdated" } });
    await new Promise((r) => setTimeout(r, 0));
    expect(entry()).toEqual({ done: 1, total: 3 });

    mockGetFirstSteps.mockResolvedValueOnce(steps(false, false, false));
    capturedEventListener?.({ payload: { type: "AccountUpdated" } });
    await new Promise((r) => setTimeout(r, 0));
    expect(entry()).toEqual({ done: 0, total: 3 });
    cleanup();
  });

  // FST-013, MKT-181 — during a fetch each price recorded waits: the steps are read once, at its end.
  it("reads the steps once a fetch ends, not at each price it records", async () => {
    const cleanup = useAppStore.getState().init();
    await new Promise((r) => setTimeout(r, 0));
    capturedEventListener?.({ payload: { type: "AssetPriceFetchProgress", done: 1, total: 2 } });
    mockGetFirstSteps.mockClear();

    capturedEventListener?.({ payload: { type: "AssetPriceUpdated" } });
    await new Promise((r) => setTimeout(r, 0));
    expect(mockGetFirstSteps).not.toHaveBeenCalled();

    mockGetFirstSteps.mockResolvedValueOnce(steps(false, false, true));
    capturedEventListener?.({
      payload: { type: "AssetPriceFetchCompleted", ok: 2, skipped: 0, unpriced: [] },
    });
    await new Promise((r) => setTimeout(r, 0));
    expect(mockGetFirstSteps).toHaveBeenCalledTimes(1);
    expect(useAppStore.getState().firstSteps?.prices).toBe(true);
    cleanup();
  });

  // FST-013-E1 — a price source chosen reads the steps again.
  it("reads the steps again once the price source changes", async () => {
    mockGetFirstSteps.mockResolvedValueOnce(steps(false, false, true));
    await useAppStore.getState().refreshExternalProvider();
    expect(useAppStore.getState().firstSteps?.prices).toBe(true);
  });

  // #1030 — every step done: the entry leaves the drawer, for good on this computer.
  it("takes the entry out of the drawer once every step is done", async () => {
    mockGetFirstSteps.mockResolvedValueOnce(steps(true, true, true));
    await useAppStore.getState().fetchFirstSteps();
    expect(entry()).toBeNull();

    mockGetFirstSteps.mockResolvedValueOnce(steps(false, false, false));
    await useAppStore.getState().fetchFirstSteps();
    expect(entry()).toBeNull();
  });

  // #1030 — "Hide from the menu", then Settings › General brings it back.
  it("hides the entry, and shows it again", async () => {
    await useAppStore.getState().fetchFirstSteps();
    useAppStore.getState().hideFirstSteps();
    expect(entry()).toBeNull();
    expect(localStorage.getItem("first_steps_hidden")).toBe("true");

    useAppStore.getState().showFirstSteps();
    expect(entry()).toEqual({ done: 0, total: 3 });
    expect(localStorage.getItem("first_steps_hidden")).toBeNull();
  });

  // #1030 — brought back from Settings, it stays though every step is done, until hidden.
  it("keeps the entry brought back, every step done", async () => {
    useAppStore.getState().showFirstSteps();
    mockGetFirstSteps.mockResolvedValueOnce(steps(true, true, true));
    await useAppStore.getState().fetchFirstSteps();
    expect(entry()).toEqual({ done: 3, total: 3 });

    useAppStore.getState().hideFirstSteps();
    expect(entry()).toBeNull();
    expect(localStorage.getItem("first_steps_kept")).toBeNull();
  });

  // FST-022 — a failed call keeps the last steps.
  it("keeps the last steps when the read fails", async () => {
    mockGetFirstSteps.mockResolvedValueOnce(steps(true, false, false));
    await useAppStore.getState().fetchFirstSteps();
    mockGetFirstSteps.mockRejectedValueOnce(new Error("ipc down"));
    await useAppStore.getState().fetchFirstSteps();
    expect(useAppStore.getState().firstSteps?.account).toBe(true);
  });
});
