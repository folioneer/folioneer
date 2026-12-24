import { renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useReachedHolding } from "./useReachedHolding";

const navigate = vi.fn();
let search: { holding?: string } = {};
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigate,
  useSearch: () => search,
}));

const scrolled = vi.fn();

// MKT-209 — a line of the outdated prices opens the account's page on its holding.
describe("useReachedHolding", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    document.body.innerHTML = '<div id="holding-row-fund"></div>';
    Element.prototype.scrollIntoView = scrolled;
    search = { holding: "fund" };
  });

  it("shows the holding once the holdings are read, then clears the param", () => {
    const { rerender } = renderHook(({ read }) => useReachedHolding("broker", read), {
      initialProps: { read: false },
    });
    expect(scrolled).not.toHaveBeenCalled();
    expect(navigate).not.toHaveBeenCalled();

    rerender({ read: true });
    expect(scrolled).toHaveBeenCalledOnce();
    expect(document.activeElement?.id).toBe("holding-row-fund");
    expect(navigate).toHaveBeenCalledWith({
      to: "/accounts/$accountId",
      params: { accountId: "broker" },
      search: {},
      replace: true,
    });
  });

  it("does nothing on a page reached without a holding", () => {
    search = {};
    renderHook(() => useReachedHolding("broker", true));
    expect(scrolled).not.toHaveBeenCalled();
    expect(navigate).not.toHaveBeenCalled();
  });

  it("clears the param of a holding the page does not list", () => {
    search = { holding: "gone" };
    renderHook(() => useReachedHolding("broker", true));
    expect(scrolled).not.toHaveBeenCalled();
    expect(navigate).toHaveBeenCalledOnce();
  });
});
