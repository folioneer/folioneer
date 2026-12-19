import type {
  AccountError,
  FractionView,
  RecordSplitDTO,
  Result,
  SplitError,
  Transaction,
} from "@/bindings";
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

  // MKT-235 — mark an unrecorded split as handled in the account.
  async addSplitMark(
    accountId: string,
    assetId: string,
    date: string,
  ): Promise<Result<null, AccountError>> {
    return commands.addSplitMark(accountId, assetId, date);
  },

  // MKT-236 — remove the mark: the split is unrecorded again where it is.
  async removeSplitMark(
    accountId: string,
    assetId: string,
    date: string,
  ): Promise<Result<null, AccountError>> {
    return commands.removeSplitMark(accountId, assetId, date);
  },
};
