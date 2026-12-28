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
        wrappers: [
          {
            id: "fr_pea",
            country: "FR",
            label_en: "PEA",
            label_fr: "PEA",
            label_de: "PEA",
            replaces: null,
          },
          {
            id: "de_bav",
            country: "DE",
            label_en: "bAV",
            label_fr: "bAV",
            label_de: "bAV",
            replaces: null,
          },
        ],
        countries: ["AD", "DE", "FR"],
        offered: [],
        generic: [],
      },
    });
  });

  // ACC-041A-E1, ACC-041E-E1 — the country, France in a new portfolio, with the choices in the
  // account form's order (ACC-045) over the core's code order.
  it("reads the portfolio's country with its choices", async () => {
    const { result } = renderHook(() => usePortfolioCountry());
    await waitFor(() => expect(result.current.country).toBe("FR"));
    expect(result.current.choices).toEqual(["FR", "DE", "AD"]);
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

  // ACC-041E / ACC-045 (#1203) — the list follows the country just chosen, and its previous
  // order comes back on a refusal.
  it("orders the choices from the country just chosen", async () => {
    let answer: (value: Awaited<ReturnType<typeof gateway.setPortfolioCountry>>) => void = () => {};
    vi.mocked(gateway.setPortfolioCountry).mockReturnValue(
      new Promise((resolve) => (answer = resolve)) as ReturnType<
        typeof gateway.setPortfolioCountry
      >,
    );
    const { result } = renderHook(() => usePortfolioCountry());
    await waitFor(() => expect(result.current.country).toBe("FR"));

    let chosen: Promise<void> = Promise.resolve();
    act(() => {
      chosen = result.current.choose("AD");
    });
    expect(result.current.choices).toEqual(["AD", "FR", "DE"]);

    await act(async () => {
      answer({ status: "error", error: { code: "InvalidCountry", country: "AD" } });
      await chosen;
    });
    expect(result.current.choices).toEqual(["FR", "DE", "AD"]);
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
