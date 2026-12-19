import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockInvoke = vi.mocked(invoke);

// Import after mock is registered so bindings.ts picks up the mock
const { feeScheduleGateway } = await import("./gateway");

describe("feeScheduleGateway — the rate of a period (FEE-035, FEE-036)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("invokes get_period_fee_rate with the annual rate and the frequency", async () => {
    const rate = {
      rate_percent_micros: 5_208,
      unusually_low: true,
      annual_rate_if_period_percent_micros: 750_000,
    };
    mockInvoke.mockResolvedValue(rate);
    const result = await feeScheduleGateway.getPeriodFeeRate(62_500, "Monthly");
    expect(mockInvoke).toHaveBeenCalledWith("get_period_fee_rate", {
      annualRatePercentMicros: 62_500,
      frequency: "Monthly",
    });
    expect(result).toEqual({ status: "ok", data: rate });
  });

  it("returns a refusal as the backend gives it (FEE-035)", async () => {
    mockInvoke.mockRejectedValueOnce({ code: "RateNotPositive" });
    expect(await feeScheduleGateway.getPeriodFeeRate(0, "Monthly")).toEqual({
      status: "error",
      error: { code: "RateNotPositive" },
    });
  });
});
