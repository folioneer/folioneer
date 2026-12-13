import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { UnpricedAsset } from "@/bindings";
import { useAppStore } from "@/lib/store";
import { UnpricedPricesModalMount } from "./UnpricedPricesModalMount";

vi.mock("@/features/unpriced_prices/UnpricedPricesModal", () => ({
  UnpricedPricesModal: ({ assets }: { assets: UnpricedAsset[] }) => (
    <div role="dialog">{assets.length}</div>
  ),
}));

describe("UnpricedPricesModalMount", () => {
  const before = useAppStore.getState();
  afterEach(() => useAppStore.setState(before));

  // DEM-016 (#1114) — a fetch of the user's prices that ends while the demo is open leaves its
  // unpriced assets waiting: they never show over the demo, and show once it is left.
  it("DEM-016: keeps the user's unpriced assets off the demo, then shows them", () => {
    const demo = before.demo;
    useAppStore.setState({ demo: { ...demo, open: true } });
    render(<UnpricedPricesModalMount />);

    act(() => useAppStore.setState({ unpricedAssets: [{} as UnpricedAsset] }));
    expect(screen.queryByRole("dialog")).toBeNull();

    act(() => useAppStore.setState({ demo: { ...demo, open: false } }));
    expect(screen.getByRole("dialog")).toHaveTextContent("1");
  });
});
