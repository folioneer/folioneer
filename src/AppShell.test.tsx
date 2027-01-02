import { render, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, it, vi } from "vitest";
import type { Account } from "@/bindings";
import { useDepositRequest } from "@/lib/depositRequest";
import { useAppStore } from "@/lib/store";
import { AppShell } from "./AppShell";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Outlet: () => null,
  useNavigate: () => vi.fn(),
  useRouterState: () => "/accounts/account-1",
  useSearch: () => ({ modal: "add-transaction", prefillAccountId: "account-1" }),
}));
vi.mock("@/features/shell/MainLayout", () => ({
  MainLayout: ({ children }: { children: ReactNode }) => children,
}));
// No answer comes: only what the shell opens is looked at.
vi.mock("@/bindings", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/bindings")>()),
  commands: new Proxy({}, { get: () => () => new Promise(() => {}) }),
  events: { event: { listen: () => new Promise(() => {}) } },
}));

// CSH-081A — two windows of one height: the later in the page is the one in front.
it("opens the deposit in front of the new transaction that asks for it", async () => {
  useAppStore.setState({
    accounts: [{ id: "account-1", name: "PEA", currency: "EUR" }] as Account[],
  });
  useDepositRequest.getState().open({ accountId: "account-1", date: "2026-03-05" });
  render(<AppShell />);

  const inPage = (id: string) => document.getElementById(id) as HTMLElement;
  await waitFor(() => expect(inPage("trx-quantity")).not.toBeNull());
  const after = inPage("trx-quantity").compareDocumentPosition(inPage("deposit-trx-amount"));
  expect(after & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});
