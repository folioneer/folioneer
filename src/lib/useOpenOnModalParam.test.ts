import { renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const mockSearch = vi.hoisted(() => vi.fn((): Record<string, unknown> => ({})));
const mockNavigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => mockNavigate,
  useSearch: () => mockSearch(),
}));

const { useOpenOnModalParam } = await import("./modalSearch");

describe("useOpenOnModalParam (#1030)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // A page reached with `?modal=<its dialog>` opens it once and clears the param.
  it("opens the dialog asked, then clears the param", () => {
    mockSearch.mockReturnValue({ modal: "add-account" });
    const open = vi.fn();
    renderHook(() => useOpenOnModalParam("add-account", open));
    expect(open).toHaveBeenCalledTimes(1);
    const arg = mockNavigate.mock.calls[0]?.[0] as {
      search: (prev: Record<string, unknown>) => unknown;
      replace?: boolean;
    };
    expect(arg.replace).toBe(true);
    expect(arg.search({ modal: "add-account" })).toEqual({ modal: undefined });
  });

  it("opens nothing for another dialog", () => {
    mockSearch.mockReturnValue({ modal: "account-import" });
    const open = vi.fn();
    renderHook(() => useOpenOnModalParam("add-account", open));
    expect(open).not.toHaveBeenCalled();
    expect(mockNavigate).not.toHaveBeenCalled();
  });
});
