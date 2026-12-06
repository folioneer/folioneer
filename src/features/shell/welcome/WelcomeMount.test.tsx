import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const { mockNavigate, mockSearch } = vi.hoisted(() => ({
  mockNavigate: vi.fn(),
  mockSearch: { value: {} as Record<string, unknown> },
}));
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => mockNavigate,
  useSearch: () => mockSearch.value,
}));
// Stub the welcome so the mount renders in isolation; surface its two exits.
vi.mock("./Welcome", () => ({
  Welcome: ({ onAnswered, onDemo }: { onAnswered: () => void; onDemo: () => void }) => (
    <div data-testid="welcome">
      <button type="button" onClick={onAnswered}>
        answer
      </button>
      <button type="button" onClick={onDemo}>
        demo
      </button>
    </div>
  ),
}));

import type { Account } from "@/bindings";
import { useAppStore } from "@/lib/store";
import { WelcomeMount } from "./WelcomeMount";

const ACCOUNT = { id: "a1", name: "PEA" } as Account;

describe("WelcomeMount (#505)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    mockSearch.value = {};
    useAppStore.setState({
      accounts: [],
      accountsRead: true,
      demo: { available: true, open: false },
    });
  });

  // #505 — a portfolio with no account opens the welcome at launch.
  it("opens at launch on a portfolio with no account", () => {
    render(<WelcomeMount />);
    expect(screen.getByTestId("welcome")).toBeInTheDocument();
  });

  // Nothing yet read is not "no account"; a portfolio with one, nor the demo, opens none.
  it.each([
    ["the accounts are not read yet", { accountsRead: false }],
    ["the portfolio has an account", { accounts: [ACCOUNT] }],
    ["the demo is open", { demo: { available: true, open: true } }],
  ])("stays closed when %s", (_case, state) => {
    useAppStore.setState(state);
    render(<WelcomeMount />);
    expect(screen.queryByTestId("welcome")).not.toBeInTheDocument();
  });

  // #505 — skipped or started from, the welcome is answered on this computer.
  it("stays closed once answered", () => {
    const { unmount } = render(<WelcomeMount />);
    fireEvent.click(screen.getByText("answer"));
    expect(screen.queryByTestId("welcome")).not.toBeInTheDocument();
    unmount();
    render(<WelcomeMount />);
    expect(screen.queryByTestId("welcome")).not.toBeInTheDocument();
  });

  // #505 — Settings › General's "Open the welcome": it opens over a portfolio with accounts,
  // and answering it clears the request from the URL.
  it("opens on demand and closes its request once answered", () => {
    useAppStore.setState({ accounts: [ACCOUNT] });
    mockSearch.value = { modal: "welcome" };
    render(<WelcomeMount />);
    fireEvent.click(screen.getByText("answer"));
    expect(mockNavigate).toHaveBeenCalledTimes(1);
  });

  // DEM-016 — exploring the demo closes the welcome unanswered.
  it("leaves the welcome unanswered when the demo opens", () => {
    render(<WelcomeMount />);
    fireEvent.click(screen.getByText("demo"));
    expect(localStorage.getItem("welcome_answered")).toBeNull();
  });
});
