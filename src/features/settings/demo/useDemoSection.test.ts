import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  openDemo: vi.fn(),
}));
const mockNavigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => mockNavigate }));

import { useAppStore } from "@/lib/store";
import * as gateway from "../gateway";
import { useDemoSection } from "./useDemoSection";

const onOpened = vi.fn();

describe("useDemoSection", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ demo: { available: true, open: false } });
  });

  // DEM-011, DEM-S3 — no demo for the portfolio's country: nothing to explore.
  it("tells whether a demo is available", () => {
    useAppStore.setState({ demo: { available: false, open: false } });
    const { result } = renderHook(() => useDemoSection(onOpened));
    expect(result.current.available).toBe(false);
  });

  // DEM-011-E1 — the demo opens on its accounts, and Settings closes.
  it("opens the demo, closes Settings and shows the accounts", async () => {
    vi.mocked(gateway.openDemo).mockResolvedValue({ status: "ok", data: null });
    const { result } = renderHook(() => useDemoSection(onOpened));
    await act(async () => {
      await result.current.explore();
    });
    expect(gateway.openDemo).toHaveBeenCalledTimes(1);
    expect(onOpened).toHaveBeenCalledTimes(1);
    expect(mockNavigate).toHaveBeenCalledWith({ to: "/accounts" });
    expect(result.current.errorKey).toBeNull();
  });

  // DEM-019A — a demo that cannot be read says so; the user's portfolio stays open.
  it("says so when the demo cannot be opened", async () => {
    vi.mocked(gateway.openDemo).mockResolvedValue({
      status: "error",
      error: { code: "Unreadable" },
    });
    const { result } = renderHook(() => useDemoSection(onOpened));
    await act(async () => {
      await result.current.explore();
    });
    expect(result.current.errorKey).toBe("settings.demo.unreadable");
    expect(onOpened).not.toHaveBeenCalled();
    expect(mockNavigate).not.toHaveBeenCalled();
  });
});
