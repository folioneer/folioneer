import { useCallback, useState } from "react";
import type { AssetPrice } from "@/bindings";
import { logger } from "@/lib/logger";
import { decimalToNumber, microToExactDecimal } from "@/lib/microUnits";
import type { I18nMessage } from "@/ui/format/i18n";
import { accountDetailsGateway } from "../gateway";
import { assetPriceMutationErrorToI18n } from "../shared/priceMessages";
import { checkPriceForm } from "../shared/validatePriceForm";

const UNKNOWN_ERROR: I18nMessage = { key: "error.Unknown" };

interface UseEditPriceProps {
  assetId: string;
  target: AssetPrice;
  onSuccess: () => void;
}

export interface UseEditPriceResult {
  date: string;
  price: string;
  setDate: (v: string) => void;
  setPrice: (v: string) => void;
  isValid: boolean;
  isSubmitting: boolean;
  /** Why the edit was refused (MKT-087). */
  error: I18nMessage | null;
  /** What is wrong with each field, shown under it (MKT-082, MKT-087). */
  priceError: I18nMessage | null;
  dateError: I18nMessage | null;
  handleSubmit: () => Promise<void>;
}

export function useEditPrice({
  assetId,
  target,
  onSuccess,
}: UseEditPriceProps): UseEditPriceResult {
  const [date, setDate] = useState(target.date);
  const [price, setPrice] = useState(() => microToExactDecimal(target.price));
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [error, setError] = useState<I18nMessage | null>(null);

  const { isValid, priceError, dateError } = checkPriceForm(price, date);

  const changeDate = useCallback((value: string) => {
    setError(null);
    setDate(value);
  }, []);

  const changePrice = useCallback((value: string) => {
    setError(null);
    setPrice(value);
  }, []);

  const handleSubmit = useCallback(async () => {
    if (!isValid) return;
    setIsSubmitting(true);
    try {
      const result = await accountDetailsGateway.updateAssetPrice(
        assetId,
        target.date,
        date,
        decimalToNumber(price),
      );
      if (result.status === "ok") {
        setError(null);
        onSuccess();
      } else {
        logger.error("[useEditPrice] updateAssetPrice failed", result.error);
        setError(assetPriceMutationErrorToI18n(result.error));
      }
    } catch (err) {
      logger.error("[useEditPrice] updateAssetPrice threw", { error: err });
      setError(UNKNOWN_ERROR);
    } finally {
      setIsSubmitting(false);
    }
  }, [isValid, assetId, target.date, date, price, onSuccess]);

  return {
    date,
    price,
    setDate: changeDate,
    setPrice: changePrice,
    isValid,
    isSubmitting,
    error,
    priceError,
    dateError,
    handleSubmit,
  };
}
