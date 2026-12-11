import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  openDemo: vi.fn(),
  getWrapperLists: vi.fn(),
  getReferenceCurrency: vi.fn(),
  setPortfolioCountry: vi.fn(),
  setReferenceCurrency: vi.fn(),
  backfillCurrencyRateHistory: vi.fn(),
}));
const mockNavigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => mockNavigate }));
const mockSnackbar = vi.hoisted(() => vi.fn());
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({ useSnackbar: () => mockSnackbar }));
const language = vi.hoisted(() => ({ system: "fr", choice: "auto", applied: vi.fn() }));
vi.mock("@/i18n/config", () => ({
  resolveBrowserLang: () => language.system,
  currentLanguageChoice: () => language.choice,
  applyLanguageChoice: language.applied,
}));

import type { WrapperLists } from "@/bindings";
import { useAppStore } from "@/lib/store";
import * as gateway from "../gateway";
import { useWelcome } from "./useWelcome";

const onAnswered = vi.fn();
const onDemo = vi.fn();

const LISTS: WrapperLists = {
  portfolio_country: "FR",
  wrappers: [
    { id: "fr_pea", country: "FR", label_en: "PEA", label_fr: "PEA", label_de: "PEA" },
    { id: "de_bav", country: "DE", label_en: "bAV", label_fr: "bAV", label_de: "bAV" },
  ],
  countries: ["AD", "DE", "ES", "FR"],
  offered: [],
  generic: [],
};

/** The hook on its essentials step, its settings read. */
async function atEssentials() {
  const hook = renderHook(() => useWelcome(onAnswered, onDemo));
  act(() => hook.result.current.start());
  await waitFor(() => expect(hook.result.current.country).toBe("FR"));
  return hook;
}

describe("useWelcome", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    language.system = "fr";
    language.choice = "auto";
    useAppStore.setState({ demo: { available: true, open: false } });
    vi.mocked(gateway.getWrapperLists).mockResolvedValue({ status: "ok", data: LISTS });
    vi.mocked(gateway.getReferenceCurrency).mockResolvedValue({
      status: "ok",
      data: { currency: "EUR", choices: ["CHF", "EUR", "USD"] },
    });
    vi.mocked(gateway.setPortfolioCountry).mockResolvedValue({ status: "ok", data: null });
    vi.mocked(gateway.setReferenceCurrency).mockResolvedValue({ status: "ok", data: null });
    vi.mocked(gateway.backfillCurrencyRateHistory).mockResolvedValue({ status: "ok", data: 0 });
  });

  // Owner, 2026-12-06 — the demo is offered only in French, and only where one exists (DEM-011).
  it("offers the demo when the system speaks French and a demo exists", () => {
    const offered = () => renderHook(() => useWelcome(onAnswered, onDemo)).result.current;
    expect(offered().demoOffered).toBe(true);
    language.system = "en";
    expect(offered().demoOffered).toBe(false);
    language.system = "fr";
    useAppStore.setState({ demo: { available: false, open: false } });
    expect(offered().demoOffered).toBe(false);
  });

  // DEM-011-E1 — exploring opens the demo on its accounts; the welcome stays unanswered.
  it("opens the demo without answering the welcome", async () => {
    vi.mocked(gateway.openDemo).mockResolvedValue({ status: "ok", data: null });
    const { result } = renderHook(() => useWelcome(onAnswered, onDemo));
    await act(async () => {
      await result.current.exploreDemo();
    });
    expect(onDemo).toHaveBeenCalledTimes(1);
    expect(onAnswered).not.toHaveBeenCalled();
    expect(mockNavigate).toHaveBeenCalledWith({ to: "/accounts" });
  });

  // DEM-019A — a demo that cannot be made says so.
  it("says so when the demo cannot be opened", async () => {
    vi.mocked(gateway.openDemo).mockResolvedValue({
      status: "error",
      error: { code: "Unreadable" },
    });
    const { result } = renderHook(() => useWelcome(onAnswered, onDemo));
    await act(async () => {
      await result.current.exploreDemo();
    });
    expect(result.current.errorKey).toBe("settings.demo.unreadable");
    expect(onDemo).not.toHaveBeenCalled();
  });

  // #505 — skipping answers the welcome and sets nothing.
  it("answers the welcome on Skip", () => {
    const { result } = renderHook(() => useWelcome(onAnswered, onDemo));
    act(() => result.current.skip());
    expect(onAnswered).toHaveBeenCalledTimes(1);
    expect(gateway.setPortfolioCountry).not.toHaveBeenCalled();
  });

  // ACC-041A-E2 — Continue writes what changed, through the core's rules, then lands on the
  // accounts; the language chosen applies.
  it("writes the settings changed on Continue, then lands on the accounts", async () => {
    const { result } = await atEssentials();
    // ACC-041E / ACC-045 — the account form's order over the core's code order.
    expect(result.current.countries).toEqual(["FR", "DE", "AD", "ES"]);
    act(() => {
      result.current.setCountry("DE");
      result.current.setCurrency("CHF");
      result.current.setLanguage("de");
    });
    await act(async () => {
      await result.current.continueToFirstSteps();
    });
    expect(gateway.setPortfolioCountry).toHaveBeenCalledWith("DE");
    expect(gateway.setReferenceCurrency).toHaveBeenCalledWith("CHF");
    expect(gateway.backfillCurrencyRateHistory).toHaveBeenCalledTimes(1);
    expect(language.applied).toHaveBeenCalledWith("de");
    expect(onAnswered).toHaveBeenCalledTimes(1);
    expect(mockNavigate).toHaveBeenCalledWith({ to: "/first-steps" });
  });

  // #505 — nothing set unconfirmed: what is left as it was is not written again.
  it("writes nothing that was left as it was", async () => {
    const { result } = await atEssentials();
    await act(async () => {
      await result.current.continueToFirstSteps();
    });
    expect(gateway.setPortfolioCountry).not.toHaveBeenCalled();
    expect(gateway.setReferenceCurrency).not.toHaveBeenCalled();
    expect(language.applied).not.toHaveBeenCalled();
    expect(onAnswered).toHaveBeenCalledTimes(1);
  });

  // ACC-041C — a country the core refuses stops on its message; the welcome stays open.
  it("stops on a refused setting", async () => {
    vi.mocked(gateway.setPortfolioCountry).mockResolvedValue({
      status: "error",
      error: { code: "InvalidCountry", country: "D1" },
    });
    const { result } = await atEssentials();
    act(() => result.current.setCountry("D1"));
    await act(async () => {
      await result.current.continueToFirstSteps();
    });
    expect(result.current.errorKey).toBe("error.currency.InvalidCountry");
    expect(onAnswered).not.toHaveBeenCalled();
    expect(mockNavigate).not.toHaveBeenCalled();
  });

  // FXR-131 — a failed fetch of the rate histories says so and keeps the choice.
  it("keeps going when the rate histories cannot be fetched", async () => {
    vi.mocked(gateway.backfillCurrencyRateHistory).mockResolvedValue({
      status: "error",
      error: { code: "ProviderUnreachable" },
    });
    const { result } = await atEssentials();
    act(() => result.current.setCurrency("USD"));
    await act(async () => {
      await result.current.continueToFirstSteps();
    });
    expect(mockSnackbar).toHaveBeenCalledWith("error.currency.ProviderUnreachable", "error");
    expect(onAnswered).toHaveBeenCalledTimes(1);
  });

  // #505 — settings that cannot be read say so; Back returns to the two choices.
  it("says so when the settings cannot be read, and goes back", async () => {
    vi.mocked(gateway.getWrapperLists).mockResolvedValue({
      status: "error",
      error: { code: "DatabaseError" },
    });
    const { result } = renderHook(() => useWelcome(onAnswered, onDemo));
    act(() => result.current.start());
    await waitFor(() => expect(result.current.errorKey).toBe("welcome.settings_unreadable"));
    act(() => result.current.back());
    expect(result.current.step).toBe("choose");
    expect(result.current.errorKey).toBeNull();
  });
});
