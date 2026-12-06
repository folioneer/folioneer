import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  getWrapperLists: vi.fn(),
  setPortfolioCountry: vi.fn(),
}));

import { useAppStore } from "@/lib/store";
import * as gateway from "../gateway";
import { usePortfolioCountry } from "./usePortfolioCountry";

describe("usePortfolioCountry", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ demo: { available: true, open: false } });
    vi.mocked(gateway.getWrapperLists).mockResolvedValue({
      status: "ok",
      data: {
        portfolio_country: "FR",
        wrappers: [],
        countries: ["FR", "DE"],
        offered: [],
        generic: [],
      },
    });
  });

  // ACC-041A-E1, ACC-041E-E1 — the country, France in a new portfolio, with the form's choices.
  it("reads the portfolio's country with its choices", async () => {
    const { result } = renderHook(() => usePortfolioCountry());
    await waitFor(() => expect(result.current.country).toBe("FR"));
    expect(result.current.choices).toEqual(["FR", "DE"]);
  });

  // ACC-041B-E1 — a choice is stored at once.
  it("stores a choice", async () => {
    vi.mocked(gateway.setPortfolioCountry).mockResolvedValue({ status: "ok", data: null });
    const { result } = renderHook(() => usePortfolioCountry());
    await waitFor(() => expect(result.current.country).toBe("FR"));
    await act(async () => {
      await result.current.choose("DE");
    });
    expect(gateway.setPortfolioCountry).toHaveBeenCalledWith("DE");
    expect(result.current.country).toBe("DE");
    expect(result.current.error).toBeNull();
  });

  // ACC-041C — a refused country puts the previous one back and says why.
  it("puts the previous country back on a refusal", async () => {
    vi.mocked(gateway.setPortfolioCountry).mockResolvedValue({
      status: "error",
      error: { code: "InvalidCountry", country: "D1" },
    });
    const { result } = renderHook(() => usePortfolioCountry());
    await waitFor(() => expect(result.current.country).toBe("FR"));
    await act(async () => {
      await result.current.choose("D1");
    });
    expect(result.current.country).toBe("FR");
    expect(result.current.error).toEqual({ key: "error.currency.InvalidCountry" });
  });

  // DEM-020 — in the demo, the portfolio's settings are not changed.
  it("is read-only in the demo", () => {
    useAppStore.setState({ demo: { available: true, open: true } });
    const { result } = renderHook(() => usePortfolioCountry());
    expect(result.current.readOnly).toBe(true);
  });
});
