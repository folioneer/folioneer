import type {
  CreateFeeScheduleDTO,
  FeeFrequency,
  FeeSchedule,
  FeeScheduleCommandError,
  FeeScheduleError,
  PeriodFeeRate,
  Result,
  UpdateFeeScheduleDTO,
} from "@/bindings";
import { commands } from "@/bindings";

/** The fee schedule's commands, each returned as the backend answers it. */
export const feeScheduleGateway = {
  // FEE-030 — create the recurring fee schedule for an (account, asset) pair.
  async createFeeSchedule(
    dto: CreateFeeScheduleDTO,
  ): Promise<Result<FeeSchedule, FeeScheduleCommandError>> {
    return commands.createFeeSchedule(dto);
  },

  // FEE-060/061 — edit the rate / end date / active flag of an existing schedule.
  async updateFeeSchedule(
    dto: UpdateFeeScheduleDTO,
  ): Promise<Result<FeeSchedule, FeeScheduleCommandError>> {
    return commands.updateFeeSchedule(dto);
  },

  // FEE-062 — remove the schedule for an (account, asset) pair.
  async deleteFeeSchedule(
    accountId: string,
    assetId: string,
  ): Promise<Result<null, FeeScheduleCommandError>> {
    return commands.deleteFeeSchedule(accountId, assetId);
  },

  // FEE-030 — load the existing schedule for an (account, asset) pair, or null.
  async getFeeSchedule(
    accountId: string,
    assetId: string,
  ): Promise<Result<FeeSchedule | null, FeeScheduleCommandError>> {
    return commands.getFeeSchedule(accountId, assetId);
  },

  // FEE-035/036 — what an annual rate takes each period, and whether it is unusually low.
  async getPeriodFeeRate(
    annualRatePercentMicros: number,
    frequency: FeeFrequency,
  ): Promise<Result<PeriodFeeRate, FeeScheduleError>> {
    return commands.getPeriodFeeRate(annualRatePercentMicros, frequency);
  },
};
