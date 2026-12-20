import type { Account } from "@/bindings";

/** ACC-061 — the accounts something can be recorded in: no form offers an archived one. */
export const openAccounts = (accounts: Account[]): Account[] => accounts.filter((a) => !a.archived);

/** ACC-061 — whether nothing can be recorded in the account: it is archived. */
export const isArchivedAccount = (accounts: Account[], accountId: string | undefined): boolean =>
  accounts.some((a) => a.id === accountId && a.archived);

/** TRF-050 / TRF-051 — the portfolio's accounts a holding of `accountId` can be transferred to. */
export const otherAccounts = (accounts: Account[], accountId: string): Account[] =>
  openAccounts(accounts).filter((a) => a.id !== accountId);

/**
 * ACC-061A — the accounts a transfer being corrected can go to: the one it went to stays shown
 * once archived, and the core refuses the correction, naming it.
 */
export const destinationsOfTransfer = (
  accounts: Account[],
  transfer: { from_account_id: string; to_account_id: string },
): Account[] => {
  const offered = otherAccounts(accounts, transfer.from_account_id);
  return accounts.filter((a) => a.id === transfer.to_account_id || offered.includes(a));
};
