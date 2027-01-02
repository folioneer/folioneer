import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { decimalToDisplayed, microToExactDecimal } from "@/lib/microUnits";
import { formatFeeRate } from "@/lib/shownFigures";
import type { PeriodFeeRateReading } from "./usePeriodFeeRate";

interface PeriodFeeRateHintProps {
  reading: PeriodFeeRateReading | null;
}

/** A figure to type, as the rate field shows it (NUM-011). */
function asTyped(micros: number): string {
  return decimalToDisplayed(microToExactDecimal(micros));
}

/**
 * Under the annual rate of a fee schedule: what it takes each period (FEE-035), absent for
 * a yearly schedule, which it would repeat; and a warning when the rate is unusually low for
 * an annual one, with the rate to type if it is in fact a period's (FEE-036).
 */
export function PeriodFeeRateHint({ reading }: PeriodFeeRateHintProps) {
  const { t } = useTranslation();
  const period = reading?.frequency.toLowerCase();
  const annualIfPeriod = reading?.rate.annual_rate_if_period_percent_micros ?? null;

  return (
    <div aria-live="polite">
      {reading && reading.frequency !== "Annually" && (
        <p
          id="fee-schedule-rate-per-period"
          className="text-xs text-m3-on-surface-variant mt-1 ml-1"
        >
          {t(`fee_schedule.rate_per_period_${period}`, {
            rate: formatFeeRate(reading.rate.rate_percent_micros),
          })}
        </p>
      )}
      {reading?.rate.unusually_low && (
        <p
          id="fee-schedule-rate-low"
          className="flex items-center gap-1 text-xs text-m3-warning mt-1 ml-1"
        >
          <AlertTriangle size={12} className="shrink-0" aria-hidden="true" />
          {annualIfPeriod === null
            ? t("fee_schedule.rate_low")
            : t(`fee_schedule.rate_low_${period}`, {
                rate: asTyped(reading.annualRatePercentMicros),
                annual: asTyped(annualIfPeriod),
              })}
        </p>
      )}
    </div>
  );
}
