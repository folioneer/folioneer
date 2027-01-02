import { fireEvent, render, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAppStore } from "@/lib/store";
import { AccountDetailsHeader } from "./AccountDetailsHeader";

const mocks = vi.hoisted(() => ({ unarchive: vi.fn(), snackbar: vi.fn() }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, values?: object) => (values ? `${key} ${JSON.stringify(values)}` : key),
    i18n: { language: "en" },
  }),
}));
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => vi.fn() }));
vi.mock("../refresh_prices/useRefreshAccountPrices", () => ({
  useRefreshAccountPrices: () => ({ isPending: false, refresh: vi.fn() }),
}));
vi.mock("../archiving/gateway", () => ({
  archivingGateway: { unarchiveAccount: mocks.unarchive },
}));
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mocks.snackbar,
  useSnackbarStore: { getState: () => ({ show: vi.fn() }) },
}));

const $ = (selector: string) => document.querySelector(selector);
const show = (archived: boolean) =>
  render(
    <AccountDetailsHeader
      accountId="old"
      view={{ isLoading: true, summary: null, readOnly: archived, archived } as never}
    />,
  );

describe("AccountDetailsHeader — an archived account (ACC-061, ACC-063)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ demo: { available: true, open: false } });
  });

  it("says that the account is archived, and only then", () => {
    const { unmount } = show(false);
    expect($("#account-details-archived-banner")).toBeNull();
    unmount();
    show(true);
    expect($("#account-details-archived-banner")?.textContent).toContain(
      "account_details.archived_banner",
    );
  });

  it("unarchives it, and tells a refusal", async () => {
    mocks.unarchive.mockResolvedValueOnce({ status: "ok", data: {} });
    show(true);
    fireEvent.click($("#account-details-unarchive") as Element);
    expect($("#account-details-unarchive")).toBeDisabled();
    await waitFor(() => expect(mocks.unarchive).toHaveBeenCalledWith("old"));
    await waitFor(() => expect($("#account-details-unarchive")).toBeEnabled());
    expect(mocks.snackbar).not.toHaveBeenCalled();
    mocks.unarchive.mockResolvedValueOnce({
      status: "error",
      error: { code: "AccountNotFound", account_id: "old" },
    });
    fireEvent.click($("#account-details-unarchive") as Element);
    await waitFor(() =>
      expect(mocks.snackbar).toHaveBeenCalledWith("error.AccountNotFound", "error"),
    );
    await waitFor(() => expect($("#account-details-unarchive")).toBeEnabled());
    mocks.unarchive.mockRejectedValueOnce(new Error("gone"));
    fireEvent.click($("#account-details-unarchive") as Element);
    await waitFor(() => expect(mocks.snackbar).toHaveBeenCalledWith("error.Unknown", "error"));
  });

  it("offers no unarchiving in the demo", () => {
    useAppStore.setState({ demo: { available: true, open: true } });
    show(true);
    expect($("#account-details-unarchive")).toBeNull();
  });
});

// AGT-069 / #1380 — the page says which AI agent created the account, and in which session.
describe("AccountDetailsHeader — who created the account", () => {
  const showCreatedBy = (createdBy: object | null) =>
    render(
      <AccountDetailsHeader
        accountId="a"
        view={
          {
            isLoading: false,
            readOnly: false,
            archived: false,
            accountCurrency: "CHF",
            headerForms: {},
            summary: { totalGlobalValue: "1,000.00", outdatedPriceCount: 0, createdBy },
          } as never
        }
      />,
    );
  const mark = {
    agent: "claude-code",
    session: "s-1",
    session_started_at: "2026-10-24T10:12:00+02:00",
  };

  // #1551 — an amount is never read in the wrong currency.
  it("gives the global value in the account's currency", () => {
    showCreatedBy(null);
    expect($("#account-details-global-value")).toHaveTextContent(
      "account_details.total_global_value: 1,000.00CHF",
    );
  });

  it("names the agent and the session", () => {
    showCreatedBy(mark);
    const line = $("#account-details-created-by")?.textContent ?? "";
    expect(line).toMatch(/^account_details\.created_by_agent /);
    expect(line).toContain('"agent":"claude-code"');
    expect(line).toContain("2026");
    expect(line).not.toContain("s-1");
  });

  it("says nothing of an account the owner created", () => {
    showCreatedBy(null);
    expect($("#account-details-created-by")).toBeNull();
  });
});
