import type {
  CorrectReturnOfCapitalDTO,
  Result,
  ReturnOfCapitalDTO,
  ReturnOfCapitalError,
  Transaction,
} from "@/bindings";
import { commands } from "@/bindings";

/** The core's two commands on a return of capital (ROC-010, ROC-030). */
export const returnOfCapitalGateway = {
  async recordReturnOfCapital(
    dto: ReturnOfCapitalDTO,
  ): Promise<Result<Transaction, ReturnOfCapitalError>> {
    return commands.recordReturnOfCapital(dto);
  },

  async correctReturnOfCapital(
    dto: CorrectReturnOfCapitalDTO,
  ): Promise<Result<Transaction, ReturnOfCapitalError>> {
    return commands.correctReturnOfCapital(dto);
  },
};
