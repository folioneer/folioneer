import { configure, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AccountSummary, OutdatedHoldingPrice, PortfolioTotal } from "@/bindings";
import { AccountTable } from "./AccountTable";

configure({ testIdAttribute: "id" });

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, unknown>) =>
      vars ? `${key} ${JSON.stringify(vars)}` : key,
    i18n: { language: "en" },
  }),
}));
vi.mock("@/lib/useToday", () => ({ useToday: () => "2026-12-23" }));
vi.mock("../useAccounts", () => ({
  useAccounts: () => ({ deleteAccount: vi.fn(), getAccountDeletionSummary: vi.fn() }),
}));
vi.mock("../useWrapperLists", () => ({ useWrapperLists: () => null }));
vi.mock("../edit_account_modal/EditAccountModal", () => ({ EditAccountModal: () => null }));

const price = (overrides: Partial<OutdatedHoldingPrice> = {}): OutdatedHoldingPrice => ({
  account_id: "broker",
  account_name: "Broker",
  asset_id: "fund",
  asset_name: "Fund",
  currency: "EUR",
  value: 4_310_000_000,
  price_date: "2026-11-27",
  ...overrides,
});

const account: AccountSummary = {
  id: "broker",
  name: "Broker",
  currency: "EUR",
  wrapper: null,
  holder: null,
  archived: false,
  total_global_value: 4_310_000_000,
  total_unrealized_pnl: null,
  ytd_performance_pct: null,
  outdated_price_count: 1,
  created_by: null,
};

let prices: OutdatedHoldingPrice[] = [];
vi.mock("../useAccountSummaries", () => ({
  useAccountSummaries: () => ({
    summaries: [account],
    holders: [],
    portfolioTotal: {
      total_global_value: 4_310_000_000,
      total_unrealized_pnl: null,
      currency: "EUR",
      incomplete: false,
      outdated_price_count: prices.length,
    } satisfies PortfolioTotal,
    outdatedPrices: prices,
    isLoading: false,
    error: null,
    refetch: vi.fn(),
  }),
}));

const onHoldingOpen = vi.fn();
const table = () => (
  <AccountTable
    searchTerm=""
    showArchived={false}
    onAccountClick={vi.fn()}
    onHoldingOpen={onHoldingOpen}
  />
);

// MKT-209 — the chip of the total opens the list of the prices it counts.
describe("the list of outdated prices", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    prices = [
      price(),
      price({
        account_id: "life",
        account_name: "Life insurance",
        value: 1_000_000_000,
        price_date: "2026-12-03",
      }),
    ];
  });

  const open = () => {
    const view = render(table());
    const chip = screen.getByRole("button", { name: /mkt\.outdated\.count/ });
    expect(chip).toHaveAttribute("id", "account-portfolio-total-outdated");
    fireEvent.click(chip);
    return view;
  };

  it("shows each price in the core's order: account, asset, value, date and age", () => {
    render(table());
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("account-portfolio-total-outdated"));

    const [, first, second] = within(screen.getByRole("dialog")).getAllByRole("row");
    expect(first).toHaveTextContent("Broker");
    expect(first).toHaveTextContent("Fund");
    expect(first).toHaveTextContent(/4\D310\D00 EUR/);
    expect(first).toHaveTextContent('Nov 27, 2026 · mkt.staleness_days_ago {"days":26}');
    expect(second).toHaveTextContent("Life insurance");
    // MKT-S10 — no usable rate: its cost.
    expect(second).toHaveTextContent(/1\D000\D00 EUR/);
  });

  it("opens the holding of a line, by a click or by the keyboard", () => {
    open();
    fireEvent.click(screen.getByTestId("outdated-price-broker-fund"));
    expect(onHoldingOpen).toHaveBeenLastCalledWith("broker", "fund");

    // The keyboard reaches the line's button, which opens it once.
    fireEvent.click(
      screen.getByRole("button", { name: /open_holding.*"account":"Life insurance"/ }),
    );
    expect(onHoldingOpen).toHaveBeenLastCalledWith("life", "fund");
    expect(onHoldingOpen).toHaveBeenCalledTimes(2);
  });

  it("closes by its button, and once no price is outdated any more", () => {
    const { rerender } = open();
    fireEvent.click(screen.getByTestId("outdated-prices-dismiss"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId("account-portfolio-total-outdated"));
    prices = [];
    rerender(table());
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.queryByTestId("account-portfolio-total-outdated")).not.toBeInTheDocument();

    // A price outdated later shows the chip, and does not open the list by itself.
    prices = [price()];
    rerender(table());
    expect(screen.getByTestId("account-portfolio-total-outdated")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
