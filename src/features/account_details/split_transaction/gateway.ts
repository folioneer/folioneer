import type { FractionView, RecordSplitDTO, Result, SplitError, Transaction } from "@/bindings";
import { commands } from "@/bindings";

/** The split's commands, each returned as the backend answers it. */
export const splitGateway = {
  // SPL-010/020 — record a stock split rescaling a held position at its date.
  async recordSplit(dto: RecordSplitDTO): Promise<Result<Transaction, SplitError>> {
    return commands.recordSplit(dto);
  },

  // FRA-025 — the Fraction recording a split with it would make, nothing written.
  async previewSplitFraction(
    dto: RecordSplitDTO,
  ): Promise<Result<FractionView | null, SplitError>> {
    return commands.previewSplitFraction(dto);
  },
};
