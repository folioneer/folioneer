import type { Account } from "@/bindings";

/** TRF-050 / TRF-051 — the portfolio's accounts a holding of `accountId` can be transferred to. */
export const otherAccounts = (accounts: Account[], accountId: string): Account[] =>
  accounts.filter((a) => a.id !== accountId);
