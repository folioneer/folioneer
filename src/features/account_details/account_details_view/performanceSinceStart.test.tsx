import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAppStore } from "@/lib/store";
import { AccountDetailsView } from "./AccountDetailsView";

const holding = {
  asset_id: "ardent",
  asset_name: "Ardent",
  asset_reference: "ARD",
  asset_currency: "EUR",
  quantity: "10",
  average_price: 100_000_000,
  cost_basis: 1_000_000_000,
  realized_pnl: 0,
  realized_lost: 0,
  current_price: 130_000_000,
  current_price_date: "2026-12-23",
  current_price_source: "Manual",
  price_outdated: false,
  unrealized_pnl: 300_000_000,
  performance_pct: 30_000_000,
  period_performance: {
    ytd: 4_000_000,
    one_year: 7_000_000,
    two_years: 12_000_000,
    five_years: null,
    ten_years: null,
  },
  dividends_received: 0,
  management_fees: 0,
  total_return_pct: 31_000_000,
  market_value: 1_300_000_000,
  current_value: 1_300_000_000,
  weight_pct: 100_000_000,
  fee_rate_percent_micros: null,
  fx_rate_date: null,
  unrecorded_splits: [],
  marked_splits: [],
  note_text: null,
  note_threshold_price: null,
  note_threshold_direction: null,
  note_alarm_triggered: false,
};

const answers: Record<string, unknown> = {
  getAccountDetails: {
    account_name: "PEA",
    holdings: [holding],
    closed_holdings: [],
    total_holding_count: 1,
    total_global_value: 1_300_000_000,
    outdated_price_count: 0,
    created_by: null,
  },
  getPriceFetchFailures: [],
};

// Every other read of the page stays unanswered.
vi.mock("../gateway", async (original) => ({
  ...(await original<object>()),
  accountDetailsGateway: new Proxy(
    {},
    {
      get: (_, read: string) => () =>
        read in answers
          ? Promise.resolve({ status: "ok", data: answers[read] })
          : new Promise(() => {}),
    },
  ),
}));
vi.mock("@tanstack/react-router", () => ({
  useParams: () => ({ accountId: "pea" }),
  useSearch: () => ({}),
  useNavigate: () => vi.fn(),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

describe("the performance of a holding on the account's page (ACD-059)", () => {
  beforeEach(() => {
    localStorage.clear();
    useAppStore.setState({
      assets: [],
      accounts: [{ id: "pea", name: "PEA", currency: "EUR" }] as never,
    });
  });

  it("ACD-S12 — is the one since the start, whatever period was chosen before the update", async () => {
    localStorage.setItem("perf_period_pea", "one_year");
    render(<AccountDetailsView />);
    expect(await screen.findByText("Ardent")).toBeInTheDocument();
    const cells = screen.getAllByText(/^30[.,]00%$/);
    expect(cells).toHaveLength(1);
    expect(screen.queryByText(/^7[.,]00%$/)).toBeNull();
  });
});
