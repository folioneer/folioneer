import { render, screen } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import i18n from "@/i18n/config";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { HoldingPriceCell } from "./HoldingPriceCell";

vi.mock("@tanstack/react-router", () => ({ useNavigate: () => vi.fn() }));

const priced = {
  assetId: "ardent",
  currentPrice: { kind: "present", formatted: "48,95" },
  staleness: { key: "mkt.staleness_days_ago", params: { days: 1 } },
  priceOutdated: false,
  fetchFailure: null,
  sourceLabel: null,
} as unknown as HoldingRowViewModel;

const show = (row: Partial<HoldingRowViewModel>, typedByHand = false) =>
  render(
    <table>
      <tbody>
        <tr>
          <HoldingPriceCell
            row={{ ...priced, ...row }}
            foreignCurrency={null}
            isPriceRefreshBlocked={typedByHand}
            readOnly
          />
        </tr>
      </tbody>
    </table>,
  );
const outdatedChip = () => document.getElementById("holding-price-outdated-ardent");
const warningIcon = () => document.getElementById("holding-price-fetch-failure-ardent");

describe("HoldingPriceCell — an outdated price and a failed fetch, one warning", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
  });

  it("mkt_s11 says once that the price is outdated and its age, and on hover to check the ticker", () => {
    show({
      staleness: { key: "mkt.staleness_days_ago", params: { days: 21 } },
      priceOutdated: true,
      fetchFailure: { key: "mkt.fetch_failure.NoData", failedOn: "2026-10-18" },
    });
    expect(outdatedChip()).toHaveTextContent("Outdated · 21d");
    expect(
      screen.getByTitle(/^No price for this ticker: check it \(tried on .*18.*\)$/),
    ).toContainElement(outdatedChip());
    expect(warningIcon()).toBeNull();
  });

  it("mkt_s12 keeps a price that is not outdated, with a warning that says why", () => {
    show({
      fetchFailure: { key: "mkt.fetch_failure.ProviderUnreachable", failedOn: "2026-10-18" },
    });
    expect(screen.getByText("48,95")).toBeInTheDocument();
    expect(outdatedChip()).toBeNull();
    expect(warningIcon()).toHaveAccessibleName(/^Provider unreachable \(tried on .*18.*\)$/);
  });

  it("mkt_158 says that the price is typed by hand, even with no price at all", () => {
    const typedByHand = () => document.getElementById("holding-price-typed-by-hand-ardent");
    const { unmount } = show(
      { currentPrice: { kind: "no_price_available" }, staleness: null },
      true,
    );
    expect(typedByHand()).toHaveAccessibleName("Price typed by hand");
    expect(screen.getByText("No price available")).toBeInTheDocument();
    unmount();
    show({});
    expect(typedByHand()).toBeNull();
  });

  it("mkt_222 warns under a missing price, and says nothing when the last fetch priced it", () => {
    const { unmount } = show({
      currentPrice: { kind: "no_price_available" },
      staleness: null,
      fetchFailure: { key: "mkt.fetch_failure.NotSaved", failedOn: "2026-10-18" },
    });
    expect(warningIcon()).toHaveAccessibleName(/^Price not saved/);
    unmount();
    show({});
    expect(warningIcon()).toBeNull();
  });
});
