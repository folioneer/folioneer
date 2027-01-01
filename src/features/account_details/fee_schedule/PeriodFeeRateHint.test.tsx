import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FeeFrequency } from "@/bindings";
import { setDisplayLocale } from "@/lib/displayLocale";
import { PeriodFeeRateHint } from "./PeriodFeeRateHint";
import type { PeriodFeeRateReading } from "./usePeriodFeeRate";

// The key, then its figures: what the line says is read through both.
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, string>) =>
      vars ? `${key} ${JSON.stringify(vars)}` : key,
    i18n: { language: "en" },
  }),
}));

const reading = (
  annualRatePercentMicros: number,
  frequency: FeeFrequency,
  ratePercentMicros: number,
  annualIfPeriod: number | null,
  unusuallyLow = annualIfPeriod !== null,
): PeriodFeeRateReading => ({
  annualRatePercentMicros,
  frequency,
  rate: {
    rate_percent_micros: ratePercentMicros,
    unusually_low: unusuallyLow,
    annual_rate_if_period_percent_micros: annualIfPeriod,
  },
});

const perPeriod = () => document.getElementById("fee-schedule-rate-per-period");
const low = () => document.getElementById("fee-schedule-rate-low");

describe("PeriodFeeRateHint (FEE-035, FEE-036)", () => {
  beforeEach(() => {
    setDisplayLocale("en");
  });
  afterEach(() => {
    setDisplayLocale("en");
  });

  // FEE-S2 — a usual rate: what it takes each quarter, and no warning.
  it("says what a usual rate takes each quarter, with no warning (FEE-S2)", () => {
    render(<PeriodFeeRateHint reading={reading(800_000, "Quarterly", 200_000, null)} />);

    expect(perPeriod()).toHaveTextContent('fee_schedule.rate_per_period_quarterly {"rate":"0.2"}');
    expect(low()).toBeNull();
  });

  // FEE-S1 — a monthly rate typed as an annual one: the rate each month, the warning, the
  // rate typed and the annual rate to type.
  it("warns of a monthly rate typed as an annual one, with the rate to type (FEE-S1)", () => {
    render(<PeriodFeeRateHint reading={reading(62_500, "Monthly", 5_208, 750_000)} />);

    expect(perPeriod()).toHaveTextContent('fee_schedule.rate_per_period_monthly {"rate":"0.0052"}');
    expect(low()).toHaveTextContent(
      'fee_schedule.rate_low_monthly {"rate":"0.0625","annual":"0.75"}',
    );
  });

  it("names the quarter in the warning of a quarterly schedule (FEE-036)", () => {
    render(<PeriodFeeRateHint reading={reading(50_000, "Quarterly", 12_500, 200_000)} />);

    expect(low()).toHaveTextContent(
      'fee_schedule.rate_low_quarterly {"rate":"0.05","annual":"0.2"}',
    );
  });

  it("writes the figures with the language's decimal separator (NUM-011)", () => {
    setDisplayLocale("fr");
    render(<PeriodFeeRateHint reading={reading(62_500, "Monthly", 5_208, 750_000)} />);

    expect(perPeriod()).toHaveTextContent('{"rate":"0,0052"}');
    expect(low()).toHaveTextContent('{"rate":"0,0625","annual":"0,75"}');
  });

  it("says nothing each period for a yearly schedule, which the field already says", () => {
    render(<PeriodFeeRateHint reading={reading(750_000, "Annually", 750_000, null)} />);

    expect(perPeriod()).toBeNull();
    expect(low()).toBeNull();
  });

  it("warns of a low yearly rate with no rate to type (FEE-036)", () => {
    render(<PeriodFeeRateHint reading={reading(50_000, "Annually", 50_000, null, true)} />);

    expect(perPeriod()).toBeNull();
    expect(low()).toHaveTextContent("fee_schedule.rate_low");
    expect(low()).not.toHaveTextContent("{");
  });

  it("shows nothing while there is no reading", () => {
    render(<PeriodFeeRateHint reading={null} />);

    expect(perPeriod()).toBeNull();
    expect(low()).toBeNull();
    expect(screen.queryByText(/fee_schedule/)).toBeNull();
  });
});
