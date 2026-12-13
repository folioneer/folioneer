import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { WrapperLists } from "@/bindings";
import { useWrapperLists } from "./useWrapperLists";

const mockGetWrapperLists = vi.fn();
const publish = vi.hoisted(() => ({ event: (_type: string) => {} }));
const mockUnlisten = vi.hoisted(() => vi.fn());
vi.mock("./gateway", () => ({
  accountGateway: {
    getWrapperLists: () => mockGetWrapperLists(),
    subscribeToEvents: (callback: (type: string) => void) => {
      publish.event = callback;
      return Promise.resolve(mockUnlisten);
    },
  },
}));

const lists = (portfolioCountry: string): WrapperLists => ({
  portfolio_country: portfolioCountry,
  wrappers: [],
  countries: [portfolioCountry],
  offered: [],
  generic: [],
});

describe("useWrapperLists", () => {
  beforeEach(() => {
    mockGetWrapperLists.mockReset();
  });

  // ACC-041B-E1 — the lists follow the portfolio's country: each opening reads them again.
  it("reads the lists again at each opening", async () => {
    mockGetWrapperLists.mockResolvedValue({ status: "ok", data: lists("FR") });
    const first = renderHook(() => useWrapperLists());
    await waitFor(() => expect(first.result.current?.portfolio_country).toBe("FR"));
    first.unmount();

    mockGetWrapperLists.mockResolvedValue({ status: "ok", data: lists("DE") });
    const second = renderHook(() => useWrapperLists());
    await waitFor(() => expect(second.result.current?.portfolio_country).toBe("DE"));
    expect(mockGetWrapperLists).toHaveBeenCalledTimes(2);
  });

  // ACC-041B-E1 (#1044) — the country changes in Settings, a dialog over the page that stays
  // mounted: the lists are read again, for that change only.
  it("reads the lists again when the portfolio's country changes", async () => {
    mockGetWrapperLists.mockResolvedValue({ status: "ok", data: lists("FR") });
    const { result } = renderHook(() => useWrapperLists());
    await waitFor(() => expect(result.current?.portfolio_country).toBe("FR"));

    mockGetWrapperLists.mockResolvedValue({ status: "ok", data: lists("DE") });
    act(() => publish.event("AccountUpdated"));
    expect(mockGetWrapperLists).toHaveBeenCalledTimes(1);
    act(() => publish.event("PortfolioCountryUpdated"));

    await waitFor(() => expect(result.current?.portfolio_country).toBe("DE"));
    expect(mockGetWrapperLists).toHaveBeenCalledTimes(2);
  });

  // ACC-041B-E1 (#1044) — the first read answers after the one the change asked for: the old
  // country's lists do not come back.
  it("drops a first read answered after the change", async () => {
    let answerFirst: (read: unknown) => void = () => {};
    mockGetWrapperLists.mockReturnValueOnce(
      new Promise((resolve) => {
        answerFirst = resolve;
      }),
    );
    const { result } = renderHook(() => useWrapperLists());

    mockGetWrapperLists.mockResolvedValue({ status: "ok", data: lists("DE") });
    act(() => publish.event("PortfolioCountryUpdated"));
    await waitFor(() => expect(result.current?.portfolio_country).toBe("DE"));
    await act(async () => answerFirst({ status: "ok", data: lists("FR") }));

    expect(result.current?.portfolio_country).toBe("DE");
  });

  // ACC-045 (#1044) — the new country's lists cannot be read: the old one's are not left shown.
  it("shows no list when the read after a change fails", async () => {
    mockGetWrapperLists.mockResolvedValue({ status: "ok", data: lists("FR") });
    const { result } = renderHook(() => useWrapperLists());
    await waitFor(() => expect(result.current?.portfolio_country).toBe("FR"));

    mockGetWrapperLists.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });
    act(() => publish.event("PortfolioCountryUpdated"));

    await waitFor(() => expect(result.current).toBeNull());
  });

  it("stops listening once left", async () => {
    mockUnlisten.mockClear();
    mockGetWrapperLists.mockResolvedValue({ status: "ok", data: lists("FR") });
    const { unmount } = renderHook(() => useWrapperLists());
    unmount();
    await waitFor(() => expect(mockUnlisten).toHaveBeenCalledTimes(1));
  });

  // Views mounted together ask once.
  it("shares one request between views mounted together", async () => {
    mockGetWrapperLists.mockResolvedValue({ status: "ok", data: lists("FR") });
    const one = renderHook(() => useWrapperLists());
    const two = renderHook(() => useWrapperLists());
    await waitFor(() => expect(two.result.current?.portfolio_country).toBe("FR"));
    expect(one.result.current?.portfolio_country).toBe("FR");
    expect(mockGetWrapperLists).toHaveBeenCalledTimes(1);
  });

  // ACC-045 — lists that cannot be read stay null.
  it("stays null when the lists cannot be read", async () => {
    mockGetWrapperLists.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });
    const { result } = renderHook(() => useWrapperLists());
    await act(async () => {
      await Promise.resolve();
    });
    await waitFor(() => expect(mockGetWrapperLists).toHaveBeenCalledTimes(1));
    expect(result.current).toBeNull();
  });
});
