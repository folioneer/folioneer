import { useEffect, useState } from "react";
import type { FeeFrequency, PeriodFeeRate } from "@/bindings";
import { logger } from "@/lib/logger";
import { decimalToMicro } from "@/lib/microUnits";
import { validateScheduleRate } from "../shared/validateFeeForm";
import { feeScheduleGateway } from "./gateway";

/** What the core read of an annual rate at a frequency, with the entry it answers. */
export interface PeriodFeeRateReading {
  annualRatePercentMicros: number;
  frequency: FeeFrequency;
  rate: PeriodFeeRate;
}

/**
 * FEE-035/036 — what the typed annual rate takes each period, read from the core each time
 * the rate or the frequency changes. Null while the rate is empty or one a schedule refuses:
 * the core's refusal is the answer for a rate the form's check lets through, such as one
 * that is zero once cut at its sixth decimal.
 */
export function usePeriodFeeRate(
  ratePercent: string,
  frequency: FeeFrequency,
): PeriodFeeRateReading | null {
  const [reading, setReading] = useState<PeriodFeeRateReading | null>(null);

  useEffect(() => {
    if (validateScheduleRate(ratePercent) !== null) {
      setReading(null);
      return;
    }
    let current = true;
    const annualRatePercentMicros = decimalToMicro(ratePercent);
    feeScheduleGateway.getPeriodFeeRate(annualRatePercentMicros, frequency).then(
      (result) => {
        if (!current) return;
        if (result.status === "error") {
          logger.warn("[usePeriodFeeRate] the core read no rate", { error: result.error });
          setReading(null);
          return;
        }
        setReading({ annualRatePercentMicros, frequency, rate: result.data });
      },
      (error: unknown) => {
        if (!current) return;
        logger.warn("[usePeriodFeeRate] the rate could not be read", { error });
        setReading(null);
      },
    );
    return () => {
      current = false;
    };
  }, [ratePercent, frequency]);

  return reading;
}
