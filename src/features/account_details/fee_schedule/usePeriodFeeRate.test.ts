import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FeeFrequency, PeriodFeeRate } from "@/bindings";
import { logger } from "@/lib/logger";
import { usePeriodFeeRate } from "./usePeriodFeeRate";

const { mockGetPeriodFeeRate } = vi.hoisted(() => ({ mockGetPeriodFeeRate: vi.fn() }));

vi.mock("./gateway", () => ({
  feeScheduleGateway: { getPeriodFeeRate: mockGetPeriodFeeRate },
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

const LOW: PeriodFeeRate = {
  rate_percent_micros: 5_208,
  unusually_low: true,
  annual_rate_if_period_percent_micros: 750_000,
};
const USUAL: PeriodFeeRate = {
  rate_percent_micros: 200_000,
  unusually_low: false,
  annual_rate_if_period_percent_micros: null,
};

const ok = (data: PeriodFeeRate) => ({ status: "ok" as const, data });

type Entry = { rate: string; frequency: FeeFrequency };

const renderRate = (initial: Entry) =>
  renderHook(({ rate, frequency }: Entry) => usePeriodFeeRate(rate, frequency), {
    initialProps: initial,
  });

describe("usePeriodFeeRate (FEE-035, FEE-036)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("reads the typed rate from the core, with the entry it answers", async () => {
    mockGetPeriodFeeRate.mockResolvedValue(ok(LOW));
    const { result } = renderRate({ rate: "0.0625", frequency: "Monthly" });

    await waitFor(() => expect(result.current).not.toBeNull());
    expect(mockGetPeriodFeeRate).toHaveBeenCalledWith(62_500, "Monthly");
    expect(result.current).toEqual({
      annualRatePercentMicros: 62_500,
      frequency: "Monthly",
      rate: LOW,
    });
  });

  it("reads again when the frequency changes", async () => {
    mockGetPeriodFeeRate.mockResolvedValueOnce(ok(LOW)).mockResolvedValueOnce(ok(USUAL));
    const { result, rerender } = renderRate({ rate: "0.8", frequency: "Monthly" });
    await waitFor(() => expect(result.current?.rate).toEqual(LOW));

    rerender({ rate: "0.8", frequency: "Quarterly" });

    await waitFor(() => expect(result.current?.rate).toEqual(USUAL));
    expect(mockGetPeriodFeeRate).toHaveBeenLastCalledWith(800_000, "Quarterly");
  });

  it.each([
    ["an empty field", ""],
    ["a rate of zero", "0"],
    ["a negative rate", "-1"],
    ["a rate of 100 %", "100"],
    ["a text that is no number", "abc"],
  ])("asks nothing and reads nothing for %s", (_case, rate) => {
    const { result } = renderRate({ rate, frequency: "Monthly" });

    expect(result.current).toBeNull();
    expect(mockGetPeriodFeeRate).not.toHaveBeenCalled();
  });

  it("forgets its reading once the rate is emptied", async () => {
    mockGetPeriodFeeRate.mockResolvedValue(ok(LOW));
    const { result, rerender } = renderRate({ rate: "0.0625", frequency: "Monthly" });
    await waitFor(() => expect(result.current).not.toBeNull());

    rerender({ rate: "", frequency: "Monthly" });

    expect(result.current).toBeNull();
  });

  it("reads nothing for a rate the core refuses, zero once cut at its sixth decimal", async () => {
    mockGetPeriodFeeRate.mockResolvedValue({
      status: "error",
      error: { code: "RateNotPositive" },
    });
    const { result } = renderRate({ rate: "0.0000001", frequency: "Monthly" });

    await waitFor(() => expect(logger.warn).toHaveBeenCalled());
    expect(mockGetPeriodFeeRate).toHaveBeenCalledWith(0, "Monthly");
    expect(result.current).toBeNull();
    expect(logger.error).not.toHaveBeenCalled();
  });

  it("ignores the answer to an entry typed over since", async () => {
    let answerFirst: (value: unknown) => void = () => {};
    mockGetPeriodFeeRate
      .mockReturnValueOnce(new Promise((resolve) => (answerFirst = resolve)))
      .mockResolvedValueOnce(ok(USUAL));
    const { result, rerender } = renderRate({ rate: "0.0625", frequency: "Monthly" });

    rerender({ rate: "0.8", frequency: "Quarterly" });
    await waitFor(() => expect(result.current?.rate).toEqual(USUAL));
    answerFirst(ok(LOW));
    await Promise.resolve();

    expect(result.current).toEqual({
      annualRatePercentMicros: 800_000,
      frequency: "Quarterly",
      rate: USUAL,
    });
  });

  // #1193 — a read that throws clears the reading shown and logs a warning.
  it("clears its reading and warns when the read throws", async () => {
    mockGetPeriodFeeRate
      .mockResolvedValueOnce(ok(LOW))
      .mockRejectedValueOnce(new Error("ipc closed"));
    const { result, rerender } = renderRate({ rate: "0.0625", frequency: "Monthly" });
    await waitFor(() => expect(result.current?.rate).toEqual(LOW));

    rerender({ rate: "0.8", frequency: "Monthly" });

    await waitFor(() => expect(logger.warn).toHaveBeenCalled());
    expect(result.current).toBeNull();
  });
});
