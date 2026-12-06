import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { WrapperLists } from "@/bindings";
import { useWrapperLists } from "./useWrapperLists";

const mockGetWrapperLists = vi.fn();
vi.mock("./gateway", () => ({
  accountGateway: { getWrapperLists: () => mockGetWrapperLists() },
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
