import type { Account, AccountError, Result } from "@/bindings";
import { commands } from "@/bindings";

/** ACC-063 — the command that unarchives an account. */
// reviewer-frontend FP: the accounts feature's gateway wraps it too, and F26 forbids
// importing a gateway across features — see PR #1242.
export const archivingGateway = {
  async unarchiveAccount(accountId: string): Promise<Result<Account, AccountError>> {
    return commands.unarchiveAccount(accountId);
  },
};
