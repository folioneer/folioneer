import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AccountSummary, OutdatedHoldingPrice, PortfolioTotal } from "@/bindings";
import { logger } from "@/lib/logger";
import { useAccountSummaries } from "./useAccountSummaries";

const mockGetAccountSummaries = vi.fn();
const mockSubscribeToEvents = vi.fn<(cb: (type: string) => void) => Promise<() => void>>(() =>
  Promise.resolve(() => {}),
);

vi.mock("./gateway", () => ({
  accountGateway: {
    getAccountSummaries: (...args: unknown[]) => mockGetAccountSummaries(...args),
    subscribeToEvents: (cb: (type: string) => void) => mockSubscribeToEvents(cb),
  },
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn() },
}));

const makeSummary = (overrides: Partial<AccountSummary> = {}): AccountSummary => ({
  holder: null,
  id: "acc-1",
  name: "Main",
  currency: "EUR",
  wrapper: null,
  total_global_value: 100_000_000,
  total_unrealized_pnl: null,
  ytd_performance_pct: null,
  archived: false,
  outdated_price_count: 0,
  created_by: null,
  ...overrides,
});

describe("useAccountSummaries", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockSubscribeToEvents.mockImplementation(() => Promise.resolve(() => {}));
  });

  // ACC-021 — happy path: gateway returns list → summaries state populated, isLoading cleared
  it("populates summaries from gateway result on mount", async () => {
    const summaries = [makeSummary(), makeSummary({ id: "acc-2", name: "Side" })];
    const total: PortfolioTotal = {
      total_global_value: 200_000_000,
      total_unrealized_pnl: null,
      currency: "EUR",
      incomplete: false,
      outdated_price_count: 0,
    };
    const outdated: OutdatedHoldingPrice[] = [
      {
        account_id: "acc-1",
        account_name: "Main",
        asset_id: "fund",
        asset_name: "Fund",
        currency: "EUR",
        value: 70_000_000,
        price_date: "2026-11-27",
      },
    ];
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: { summaries, total, holders: [], outdated_prices: outdated },
    });

    const { result } = renderHook(() => useAccountSummaries());
    await act(async () => {});

    expect(result.current.summaries).toEqual(summaries);
    // MKT-209 — the outdated prices as the core gives them.
    expect(result.current.outdatedPrices).toEqual(outdated);
    // ACC-027 — the backend's portfolio total is exposed as given, never recomputed.
    expect(result.current.portfolioTotal).toEqual(total);
    expect(result.current.isLoading).toBe(false);
    expect(result.current.error).toBeNull();
  });

  // Typed-error path — DatabaseError surfaces via presenter
  it("maps backend DatabaseError to error.DatabaseError and clears isLoading", async () => {
    mockGetAccountSummaries.mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });

    const { result } = renderHook(() => useAccountSummaries());
    await act(async () => {});

    expect(result.current.error).toEqual({ key: "error.DatabaseError" });
    expect(result.current.isLoading).toBe(false);
    expect(result.current.summaries).toEqual([]);
    expect(result.current.portfolioTotal).toBeNull();
  });

  // Throw path — gateway rejection falls back to UNKNOWN_ERROR
  it("falls back to UNKNOWN_ERROR when gateway throws", async () => {
    mockGetAccountSummaries.mockRejectedValue(new Error("boom"));

    const { result } = renderHook(() => useAccountSummaries());
    await act(async () => {});

    expect(result.current.error).toEqual({ key: "error.Unknown" });
    expect(result.current.isLoading).toBe(false);
    expect(logger.error).toHaveBeenCalledWith("[useAccountSummaries] fetch threw", {
      error: expect.any(Error),
    });
  });

  // ACC-013B — after a failed first read, an event's re-read never shows the empty state: the
  // error stays until a read succeeds.
  it("keeps the error while an event reads again, and clears it on success", async () => {
    let onEvent: ((type: string) => void) | null = null;
    mockSubscribeToEvents.mockImplementation((cb: (type: string) => void) => {
      onEvent = cb;
      return Promise.resolve(() => {});
    });
    mockGetAccountSummaries.mockResolvedValueOnce({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const { result } = renderHook(() => useAccountSummaries());
    await act(async () => {});

    let answer: (value: unknown) => void = () => {};
    mockGetAccountSummaries.mockReturnValueOnce(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    await act(async () => onEvent?.("AccountUpdated"));
    expect(result.current.error).toEqual({ key: "error.DatabaseError" });

    await act(async () =>
      answer({ status: "ok", data: { summaries: [makeSummary()], total: null, holders: [] } }),
    );
    expect(result.current.error).toBeNull();
    expect(result.current.summaries).toHaveLength(1);
  });

  // ACC-021 — re-fetches when AccountUpdated / AssetPriceUpdated events fire
  it("re-fetches summaries when relevant events arrive", async () => {
    let capturedCallback: ((type: string) => void) | null = null;
    mockSubscribeToEvents.mockImplementation((cb: (type: string) => void) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: {
        summaries: [],
        total: {
          total_global_value: 0,
          total_unrealized_pnl: null,
          currency: "EUR",
          incomplete: false,
          outdated_price_count: 0,
        },
      },
    });

    renderHook(() => useAccountSummaries());
    await act(async () => {});
    const beforeCount = mockGetAccountSummaries.mock.calls.length;

    await act(async () => {
      capturedCallback?.("AssetPriceUpdated");
    });

    expect(mockGetAccountSummaries.mock.calls.length).toBeGreaterThan(beforeCount);
  });

  // TODO-083 / AGT-036 — a recording, the owner's or an agent's, moves the global view
  // without leaving the page.
  it("re-fetches summaries when a transaction is recorded", async () => {
    let capturedCallback: ((type: string) => void) | null = null;
    mockSubscribeToEvents.mockImplementation((cb: (type: string) => void) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: {
        summaries: [],
        total: {
          total_global_value: 0,
          total_unrealized_pnl: null,
          currency: "EUR",
          incomplete: false,
          outdated_price_count: 0,
        },
      },
    });

    renderHook(() => useAccountSummaries());
    await act(async () => {});
    const beforeCount = mockGetAccountSummaries.mock.calls.length;

    await act(async () => {
      capturedCallback?.("TransactionUpdated");
    });

    expect(mockGetAccountSummaries.mock.calls.length).toBe(beforeCount + 1);
  });

  // ACC-033 — a rate or pair change moves the converted values and the total.
  it.each([
    "CurrencyRateUpdated",
    "CurrencyPairUpdated",
    // FXR-126 — the total is in the reference currency chosen.
    "ReferenceCurrencyUpdated",
  ])("re-fetches summaries when %s arrives", async (eventType) => {
    let capturedCallback: ((type: string) => void) | null = null;
    mockSubscribeToEvents.mockImplementation((cb: (type: string) => void) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: {
        summaries: [],
        total: {
          total_global_value: 0,
          total_unrealized_pnl: null,
          currency: "EUR",
          incomplete: false,
          outdated_price_count: 0,
        },
      },
    });

    renderHook(() => useAccountSummaries());
    await act(async () => {});
    const beforeCount = mockGetAccountSummaries.mock.calls.length;

    await act(async () => {
      capturedCallback?.(eventType);
    });

    expect(mockGetAccountSummaries.mock.calls.length).toBeGreaterThan(beforeCount);
  });

  // Unrelated events do NOT trigger a re-fetch (cheap noise filter)
  it("ignores unrelated event types", async () => {
    let capturedCallback: ((type: string) => void) | null = null;
    mockSubscribeToEvents.mockImplementation((cb: (type: string) => void) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: {
        summaries: [],
        total: {
          total_global_value: 0,
          total_unrealized_pnl: null,
          currency: "EUR",
          incomplete: false,
          outdated_price_count: 0,
        },
      },
    });

    renderHook(() => useAccountSummaries());
    await act(async () => {});
    const beforeCount = mockGetAccountSummaries.mock.calls.length;

    await act(async () => {
      capturedCallback?.("SomethingUnrelated");
    });

    expect(mockGetAccountSummaries.mock.calls.length).toBe(beforeCount);
  });
});

describe("useAccountSummaries — bulk-fetch coalescing (MKT-181)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("skips AssetPriceUpdated during an active fetch, reloads on completion", async () => {
    const { useAppStore } = await import("@/lib/store");
    let capturedCallback: ((type: string) => void) | null = null;
    mockSubscribeToEvents.mockImplementation((cb) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: {
        summaries: [makeSummary()],
        total: {
          total_global_value: 0,
          total_unrealized_pnl: null,
          currency: "EUR",
          incomplete: false,
          outdated_price_count: 0,
        },
      },
    });

    useAppStore.setState({ priceFetch: { active: true, done: 1, total: 3 } });
    renderHook(() => useAccountSummaries());
    await act(async () => {});
    const initialCalls = mockGetAccountSummaries.mock.calls.length;

    await act(async () => {
      capturedCallback?.("AssetPriceUpdated");
    });
    expect(mockGetAccountSummaries.mock.calls.length).toBe(initialCalls);

    useAppStore.setState({ priceFetch: { active: false, done: 0, total: 0 } });
    await act(async () => {
      capturedCallback?.("AssetPriceFetchCompleted");
    });
    expect(mockGetAccountSummaries.mock.calls.length).toBe(initialCalls + 1);
  });
  // F29 — a change re-fetches the summaries without a loading state: the rows stay mounted.
  it("keeps the summaries on screen while a change re-fetches them", async () => {
    let capturedCallback: ((type: string) => void) | null = null;
    mockSubscribeToEvents.mockImplementation((cb: (type: string) => void) => {
      capturedCallback = cb;
      return Promise.resolve(() => {});
    });
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: {
        summaries: [],
        total: {
          total_global_value: 0,
          total_unrealized_pnl: null,
          currency: "EUR",
          incomplete: false,
          outdated_price_count: 0,
        },
      },
    });
    const { result } = renderHook(() => useAccountSummaries());
    await act(async () => {});
    expect(result.current.isLoading).toBe(false);
    mockGetAccountSummaries.mockReturnValue(new Promise(() => {}));

    act(() => {
      capturedCallback?.("AccountUpdated");
    });

    expect(result.current.isLoading).toBe(false);
  });
  // F29 — a retry the user asks for (the Retry button) shows the loading state.
  it("shows the loading state while the user retries", async () => {
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: {
        summaries: [],
        total: {
          total_global_value: 0,
          total_unrealized_pnl: null,
          currency: "EUR",
          incomplete: false,
          outdated_price_count: 0,
        },
      },
    });
    const { result } = renderHook(() => useAccountSummaries());
    await act(async () => {});
    expect(result.current.isLoading).toBe(false);
    mockGetAccountSummaries.mockReturnValue(new Promise(() => {}));

    act(() => {
      void result.current.refetch();
    });

    expect(result.current.isLoading).toBe(true);
  });

  // F29 — when two loads overlap, the earlier one answering last never replaces the newer.
  it("drops an earlier load that answers last (F29)", async () => {
    let refetch: (type: string) => void = () => {};
    mockSubscribeToEvents.mockImplementation((cb: (type: string) => void) => {
      refetch = cb;
      return Promise.resolve(() => {});
    });
    let answerFirst: (value: unknown) => void = () => {};
    const newer = [makeSummary({ id: "acc-new", name: "Newer" })];
    mockGetAccountSummaries
      .mockImplementationOnce(() => new Promise((resolve) => (answerFirst = resolve)))
      .mockResolvedValueOnce({ status: "ok", data: { summaries: newer, total: null } });
    const { result } = renderHook(() => useAccountSummaries());

    await act(async () => {
      refetch("AccountUpdated");
    });
    await act(async () => {
      answerFirst({ status: "ok", data: { summaries: [makeSummary()], total: null } });
    });

    expect(result.current.summaries.map((summary) => summary.id)).toEqual(["acc-new"]);
  });

  // ACC-051 — the holder chosen is sent to the core, and the holders it gives are kept.
  it("reads one holder's accounts and keeps the holders", async () => {
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: { summaries: [], total: null, holders: ["Claire", "Marc"] },
    });
    const { result } = renderHook(() => useAccountSummaries("Claire"));
    await act(async () => {});
    expect(mockGetAccountSummaries).toHaveBeenCalledWith("Claire");
    expect(result.current.holders).toEqual(["Claire", "Marc"]);
  });

  // ACC-013 (#446) — a change of the holder the table is read for shows the loading state.
  it("shows the loading state while another holder's accounts are read", async () => {
    mockGetAccountSummaries.mockResolvedValue({
      status: "ok",
      data: { summaries: [], total: null, holders: ["Claire", "Marc"] },
    });
    const { result, rerender } = renderHook(({ holder }) => useAccountSummaries(holder), {
      initialProps: { holder: null as string | null },
    });
    await act(async () => {});
    expect(result.current.isLoading).toBe(false);

    mockGetAccountSummaries.mockReturnValue(new Promise(() => {}));
    rerender({ holder: "Marc" });
    expect(result.current.isLoading).toBe(true);
  });
});
