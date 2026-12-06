import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  leaveDemo: vi.fn(),
}));
const mockNavigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => mockNavigate }));
const mockShow = vi.hoisted(() => vi.fn());
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({ useSnackbar: () => mockShow }));
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

import { useAppStore } from "@/lib/store";
import * as gateway from "../gateway";
import { useDemoBanner } from "./useDemoBanner";

describe("useDemoBanner", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ demo: { available: true, open: true } });
  });

  // DEM-012 — the banner shows while the demo is open, and only then.
  it("follows whether the demo is open", () => {
    const { result } = renderHook(() => useDemoBanner());
    expect(result.current.open).toBe(true);
    act(() => useAppStore.setState({ demo: { available: true, open: false } }));
    expect(result.current.open).toBe(false);
  });

  // DEM-013 — leaving returns to the user's accounts.
  it("leaves the demo for the accounts page", async () => {
    vi.mocked(gateway.leaveDemo).mockResolvedValue({ status: "ok", data: null });
    const { result } = renderHook(() => useDemoBanner());
    await act(async () => {
      await result.current.leave();
    });
    expect(gateway.leaveDemo).toHaveBeenCalledTimes(1);
    expect(mockNavigate).toHaveBeenCalledWith({ to: "/accounts" });
    expect(result.current.leaving).toBe(false);
  });

  // DEM-019 — a refused leave says so and stays where it is.
  it("says so when leaving fails", async () => {
    vi.mocked(gateway.leaveDemo).mockResolvedValue({
      status: "error",
      error: { code: "NotOpen" },
    });
    const { result } = renderHook(() => useDemoBanner());
    await act(async () => {
      await result.current.leave();
    });
    expect(mockShow).toHaveBeenCalledWith("demo.leave_error", "error");
    expect(mockNavigate).not.toHaveBeenCalled();
  });
});
