import type { AccountError, AccountFeeDTO, Result, Transaction } from "@/bindings";
import { commands } from "@/bindings";

/** AFE-020 — the command that records an Account Fee. */
export const accountFeeGateway = {
  async recordAccountFee(dto: AccountFeeDTO): Promise<Result<Transaction, AccountError>> {
    return commands.recordAccountFee(dto);
  },
};
