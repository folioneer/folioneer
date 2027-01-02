import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { FractionView, FreeSharesDTO, FreeSharesError } from "@/bindings";
import { getLastOperationDate, setLastOperationDate } from "@/lib/lastOperationDateStorage";
import { logger } from "@/lib/logger";
import { decimalToQuantity, isPositiveQuantity } from "@/lib/microUnits";
import { quoting, type ShownText } from "@/lib/shownFigures";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { useLatestCheck } from "@/ui/hooks/useLatestCheck";
import { accountDetailsGateway } from "../gateway";
import { useFractionPart } from "../shared/fraction/useFractionPart";
import { fractionSoldMessage, freeSharesWithFractionMessage } from "../shared/fractionMessages";
import { fractionRefusalToI18n, freeSharesErrorToI18n } from "../shared/recordingErrors";
import { validateAmount, validateDate } from "../shared/validateCashForm";

/** A holding the free shares can be attributed to — active, non-cash (FSD-011/020). */
export interface FreeSharesHolding {
  assetId: string;
  assetName: string;
  assetCurrency: string;
}

/** Edit-mode context (FSD-040): the transaction being corrected; the asset is immutable. */
export interface FreeSharesEditMode {
  transactionId: string;
  lockedAssetId: string;
  lockedAssetName: string;
  /** Current values to prefill the form when correcting an existing distribution. */
  initialDate?: string;
  initialQuantity?: string;
  initialNote?: string;
}

/** A figure as typed: digits, an optional point and sign. */
const FIGURE = /^[+-]?(\d+\.?\d*|\.\d+)$/;

interface UseFreeSharesTransactionProps {
  accountId: string;
  onSubmitSuccess?: () => void;
  editMode?: FreeSharesEditMode;
}

interface FreeSharesFormData {
  assetId: string;
  date: string;
  quantity: string;
  note: string;
}

export function useFreeSharesTransaction({
  accountId,
  onSubmitSuccess,
  editMode,
}: UseFreeSharesTransactionProps) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();

  // FSD-040 — in edit mode the distributing asset is fixed.
  const isAssetLocked = editMode != null;

  const [formData, setFormData] = useState<FreeSharesFormData>(() => ({
    assetId: editMode?.lockedAssetId ?? "",
    date: editMode?.initialDate ?? getLastOperationDate(accountId),
    quantity: editMode?.initialQuantity ?? "",
    note: editMode?.initialNote ?? "",
  }));
  const [error, setError] = useState<I18nMessage | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);
  // FRA-024 — a fraction sold for cash with them, when recording (a correction carries none).
  const fraction = useFractionPart(formData.date);
  const withFraction = !editMode && fraction.data.sold;

  // FSD-021 — asset selected, quantity strictly positive, date valid; with a fraction, the
  // shares delivered may be none (FRA-024A).
  // F32 — with a fraction, any figure typed is sent: the core judges none or a negative.
  const quantityTyped = withFraction
    ? FIGURE.test(formData.quantity.trim())
    : validateAmount(formData.quantity) === null &&
      isPositiveQuantity(decimalToQuantity(formData.quantity));
  const fieldsValid =
    formData.assetId !== "" && quantityTyped && validateDate(formData.date) === null;

  // FRA-025 — the core previews the Fraction: its cost, its result.
  const previewRequest = useMemo<FreeSharesDTO | null>(
    () =>
      withFraction && fieldsValid && fraction.dto
        ? {
            account_id: accountId,
            asset_id: formData.assetId,
            date: formData.date,
            quantity: decimalToQuantity(formData.quantity),
            note: null,
            fraction: fraction.dto,
          }
        : null,
    [withFraction, fieldsValid, fraction.dto, accountId, formData],
  );
  const logFailure = useCallback(
    (cause: unknown) => logger.error("[useFreeSharesTransaction] preview failed", { error: cause }),
    [],
  );
  const preview = useLatestCheck<FreeSharesDTO, FractionView | null, FreeSharesError>(
    previewRequest,
    accountDetailsGateway.previewFreeSharesFraction,
    logFailure,
  );
  const previewRefusal = preview.error
    ? fractionRefusalToI18n(preview.error, freeSharesErrorToI18n)
    : null;

  const isFormValid =
    fieldsValid && (!withFraction || (fraction.dto != null && preview.data != null));

  const handleChange = useCallback(
    (field: keyof FreeSharesFormData, value: string) => {
      // The asset is immutable in edit mode (FSD-040) — ignore selector changes.
      if (field === "assetId" && isAssetLocked) return;
      setFormData((prev) => ({ ...prev, [field]: value }));
    },
    [isAssetLocked],
  );

  const handleSubmit = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      // FRA-024 — with a fraction, recording follows the core's preview.
      if (withFraction && preview.data == null) return;
      const quantityErr = withFraction ? null : validateAmount(formData.quantity);
      const dateErr = validateDate(formData.date);
      const validationError =
        formData.assetId === "" ? { key: "error.AssetNotHeld" } : (quantityErr ?? dateErr);
      if (validationError) {
        setError(validationError);
        return;
      }

      setError(null);
      setIsSubmitting(true);
      try {
        const quantity = decimalToQuantity(formData.quantity);
        const note = formData.note || null;

        const result = editMode
          ? // FSD-040 — edit reuses correct_transaction; the FreeShares branch on the
            // backend re-packs the zero-cost convention, so the money fields it carries
            // are inert (unit_price 0, exchange_rate 1.0, fees 0).
            await accountDetailsGateway.correctTransaction(editMode.transactionId, accountId, {
              date: formData.date,
              quantity,
              unit_price: 0,
              exchange_rate: 1_000_000,
              fees: 0,
              total_amount: null,
              note,
            })
          : await accountDetailsGateway.recordFreeShares({
              account_id: accountId,
              asset_id: formData.assetId,
              date: formData.date,
              quantity,
              note,
              fraction: withFraction ? (fraction.dto ?? null) : null,
            });

        if (result.status === "error") {
          logger.error("[useFreeSharesTransaction] recordFreeShares failed", {
            error: result.error,
          });
          // An oversell says both quantities (FRA-024).
          setError(fractionRefusalToI18n(result.error, freeSharesErrorToI18n));
          return;
        }
        if (!editMode) setLastOperationDate(accountId, formData.date);
        showSnackbar(t("free_shares.recorded"), "success");
        onSubmitSuccess?.();
      } finally {
        setIsSubmitting(false);
      }
    },
    [
      accountId,
      formData,
      editMode,
      withFraction,
      fraction.dto,
      preview.data,
      t,
      showSnackbar,
      onSubmitSuccess,
    ],
  );

  /** FRA-025 — the summary lines, for the asset named `asset`. */
  const fractionSummary = useCallback(
    (asset: string, currency: string, locale: string): ShownText[] => {
      const view = preview.data;
      if (!withFraction || !view) return [];
      const delivered = decimalToQuantity(formData.quantity);
      return [
        quoting((quantity) => {
          const shares = freeSharesWithFractionMessage(
            delivered,
            view,
            asset,
            formData.date,
            locale,
            quantity,
          );
          return t(shares.key, shares.vars);
        }),
        quoting((quantity) => {
          const sold = fractionSoldMessage(view, asset, currency, locale, quantity);
          return t(sold.key, sold.vars);
        }),
      ];
    },
    [preview.data, withFraction, formData.quantity, formData.date, t],
  );

  return {
    formData,
    fraction: fraction.data,
    handleFractionChange: fraction.handleChange,
    fractionSummary,
    error: error ?? previewRefusal,
    isSubmitting,
    isFormValid,
    isAssetLocked,
    handleChange,
    handleSubmit,
  };
}
