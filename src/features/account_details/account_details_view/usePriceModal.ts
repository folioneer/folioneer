import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { getLastOperationDate, setLastOperationDate } from "@/lib/lastOperationDateStorage";
import { logger } from "@/lib/logger";
import { decimalToNumber } from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { todayIso } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";
import { accountDetailsGateway } from "../gateway";
import { assetPriceMutationErrorToI18n } from "../shared/priceMessages";
import type { PriceableAsset } from "../shared/types";
import { checkPriceForm } from "../shared/validatePriceForm";

export interface UsePriceModalProps {
  /** Active non-cash holdings selectable in the asset combobox (MKT-011). */
  assets: PriceableAsset[];
  /** Asset pre-selected when the modal opens (the holding it was launched from). */
  initialAssetId: string;
  /** Account whose stored last-operation date seeds the date field (MKT-011); null where no
   * active holding gives the asset: the date starts at today (MKT-075A). */
  accountId: string | null;
  onSubmitSuccess?: () => void;
  /**
   * Refresh-only callback for "record & add another" — keeps the modal open
   * (MKT-014). Receives the asset the price was recorded for, so the price
   * history list refreshes only when it matches the displayed asset.
   */
  onRecorded?: (assetId: string) => void;
}

export interface UsePriceModalResult {
  assetId: string;
  date: string;
  price: string;
  selectedCurrency: string;
  /** Why the price was not recorded (MKT-029). */
  error: I18nMessage | null;
  /** What is wrong with each field, shown under it (MKT-029). */
  priceError: I18nMessage | null;
  dateError: I18nMessage | null;
  isSubmitting: boolean;
  isFormValid: boolean;
  handleAssetChange: (assetId: string) => void;
  handleChange: (field: "date" | "price", value: string) => void;
  handleSubmit: (e: React.FormEvent) => Promise<void>;
  handleAddAnother: () => Promise<void>;
}

const UNKNOWN_ERROR: I18nMessage = { key: "error.Unknown" };

export function usePriceModal({
  assets,
  initialAssetId,
  accountId,
  onSubmitSuccess,
  onRecorded,
}: UsePriceModalProps): UsePriceModalResult {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const [assetId, setAssetId] = useState(initialAssetId);
  const [date, setDate] = useState(() =>
    accountId === null ? todayIso() : getLastOperationDate(accountId),
  );
  const [price, setPrice] = useState("");
  const [submitError, setSubmitError] = useState<I18nMessage | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);

  const selectedCurrency = useMemo(
    () => assets.find((a) => a.assetId === assetId)?.assetCurrency ?? "",
    [assets, assetId],
  );

  const { isValid, priceError, dateError } = checkPriceForm(price, date);
  const isFormValid = assetId.length > 0 && isValid;

  // Switching the asset clears the price — a price belongs to one asset (MKT-011).
  const handleAssetChange = useCallback((nextAssetId: string) => {
    setSubmitError(null);
    setAssetId(nextAssetId);
    setPrice("");
  }, []);

  const handleChange = useCallback((field: "date" | "price", value: string) => {
    setSubmitError(null);
    if (field === "date") setDate(value);
    else setPrice(value);
  }, []);

  // Records the price; returns true on success. Shared by the primary submit and
  // the "add another" flow (MKT-014).
  const record = useCallback(async (): Promise<boolean> => {
    if (!isFormValid) return false;
    setIsSubmitting(true);
    try {
      const result = await accountDetailsGateway.recordAssetPrice(
        assetId,
        date,
        decimalToNumber(price),
      );
      if (result.status === "ok") {
        // Remember the date so the next operation on this account pre-fills it,
        // consistent with every other operation hook (MKT-011).
        if (accountId !== null) setLastOperationDate(accountId, date);
        showSnackbar(t("price_modal.success"));
        return true;
      }
      logger.error("[usePriceModal] recordAssetPrice failed", result.error);
      setSubmitError(assetPriceMutationErrorToI18n(result.error));
      return false;
    } catch (err) {
      logger.error("[usePriceModal] recordAssetPrice threw", { error: err });
      setSubmitError(UNKNOWN_ERROR);
      return false;
    } finally {
      setIsSubmitting(false);
    }
  }, [isFormValid, assetId, accountId, date, price, showSnackbar, t]);

  const handleSubmit = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      if (await record()) {
        onSubmitSuccess?.();
      }
    },
    [record, onSubmitSuccess],
  );

  // MKT-014 — record and keep the modal open: refresh, then clear the price while
  // keeping the asset and date for the next quick entry.
  const handleAddAnother = useCallback(async () => {
    if (await record()) {
      onRecorded?.(assetId);
      setPrice("");
    }
  }, [record, onRecorded, assetId]);

  return {
    assetId,
    date,
    price,
    selectedCurrency,
    error: submitError,
    priceError,
    dateError,
    isSubmitting,
    isFormValid,
    handleAssetChange,
    handleChange,
    handleSubmit,
    handleAddAnother,
  };
}
