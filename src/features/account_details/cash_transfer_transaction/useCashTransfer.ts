import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  CashTransferDTO,
  CashTransferPreview,
  CorrectCashTransferDTO,
  TransferError,
} from "@/bindings";
import { getLastOperationDate, setLastOperationDate } from "@/lib/lastOperationDateStorage";
import { logger } from "@/lib/logger";
import { decimalToMicro, microToFieldDecimal } from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { useLatestCheck } from "@/ui/hooks/useLatestCheck";
import { accountDetailsGateway } from "../gateway";
import type { TransferDestination } from "../shared/types";
import { type CashTransferRefusal, cashTransferErrorToI18n } from "./presenter";

/** A figure as typed: digits, an optional point and sign. */
const FIGURE = /^[+-]?(\d+\.?\d*|\.\d+)$/;
const CHECK_FAILED: I18nMessage = { key: "error.Unknown" };

/** Edit-mode context: the cash transfer corrected; its accounts are fixed (TRF-074). */
export interface CashTransferEditMode {
  transferId: string;
  toAccountId: string;
  initialDate: string;
  /** The amount and the rate as field decimals. */
  initialAmount: string;
  initialRate: string;
  initialNote: string;
}

interface UseCashTransferProps {
  /** The sending account. */
  accountId: string;
  /** The sending account's currency. */
  accountCurrency: string;
  destinations: TransferDestination[];
  onSubmitSuccess?: () => void;
  editMode?: CashTransferEditMode;
}

interface CashTransferFormData {
  date: string;
  toAccountId: string;
  amount: string;
  rate: string;
  note: string;
}

/** The line under the rate: hidden once typed or filled from a correction, while the rate is
 * read, the stored rate found, or none stored. */
export type StoredCashRate = "typed" | "loading" | "stored" | "none";

type Draft = CashTransferDTO | CorrectCashTransferDTO;

/** TRF-072B — the core previews the transfer, or its correction, nothing written. */
function preview(draft: Draft) {
  return "transfer_id" in draft
    ? accountDetailsGateway.previewCashTransferCorrection(draft)
    : accountDetailsGateway.previewCashTransfer(draft);
}

/**
 * #619 (window.md § cash-transfer-form) — the form of a cash transfer to another account,
 * recorded or corrected: the stored rate of the date between two currencies (TRF-061), the
 * core's preview of the transfer as typed (TRF-072B) and the save. Any figure is sent, the
 * core judging it (F32).
 */
export function useCashTransfer({
  accountId,
  accountCurrency,
  destinations,
  onSubmitSuccess,
  editMode,
}: UseCashTransferProps) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();

  const [formData, setFormData] = useState<CashTransferFormData>(() => ({
    date: editMode?.initialDate ?? getLastOperationDate(accountId),
    toAccountId: editMode?.toAccountId ?? "",
    amount: editMode?.initialAmount ?? "",
    rate: editMode?.initialRate ?? "",
    note: editMode?.initialNote ?? "",
  }));
  // A correction's filled rate counts as typed.
  const [rateTyped, setRateTyped] = useState(!!editMode);
  const [storedRate, setStoredRate] = useState<StoredCashRate>(editMode ? "typed" : "loading");
  const [refusal, setRefusal] = useState<CashTransferRefusal | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);

  const destination = destinations.find((d) => d.id === formData.toAccountId) ?? null;
  const betweenCurrencies = destination !== null && destination.currency !== accountCurrency;

  // TRF-061 — the rate the core would take for the date, read again when the date or the
  // receiving account changes, until the owner types one.
  useEffect(() => {
    if (!betweenCurrencies || rateTyped || formData.date === "") {
      return;
    }
    let isMounted = true;
    setStoredRate("loading");
    const show = (rate: number | null) => {
      setStoredRate(rate === null ? "none" : "stored");
      setFormData((prev) => ({ ...prev, rate: rate === null ? "" : microToFieldDecimal(rate) }));
    };
    accountDetailsGateway
      .getTransferRate(accountId, formData.toAccountId, formData.date)
      .then((result) => {
        if (!isMounted) return;
        if (result.status === "error") {
          logger.error("[useCashTransfer] the stored rate was not read", { error: result.error });
        }
        show(result.status === "ok" ? result.data : null);
      })
      .catch((cause: unknown) => {
        logger.error("[useCashTransfer] the stored rate was not read", { error: cause });
        if (isMounted) show(null);
      });
    return () => {
      isMounted = false;
    };
  }, [accountId, betweenCurrencies, formData.toAccountId, formData.date, rateTyped]);

  // The transfer as typed, once its account is chosen, its day given and its figures read
  // as such; the core judges them. A rate left as the stored one is not sent: the core takes
  // it, or says none is stored (TRF-072). The note is left out: typing it previews nothing
  // again.
  const draft = useMemo<Draft | null>(() => {
    if (destination === null || formData.date === "") return null;
    if (!FIGURE.test(formData.amount.trim())) return null;
    const sendsRate = betweenCurrencies && rateTyped;
    if (sendsRate && !FIGURE.test(formData.rate.trim())) return null;
    const figures = {
      date: formData.date,
      amount_micros: decimalToMicro(formData.amount),
      exchange_rate: sendsRate ? decimalToMicro(formData.rate) : null,
      note: null,
    };
    return editMode
      ? { transfer_id: editMode.transferId, ...figures }
      : { from_account_id: accountId, to_account_id: destination.id, ...figures };
  }, [
    accountId,
    destination,
    betweenCurrencies,
    rateTyped,
    editMode,
    formData.date,
    formData.amount,
    formData.rate,
  ]);

  const logFailure = useCallback(
    (cause: unknown) => logger.error("[useCashTransfer] the preview failed", { error: cause }),
    [],
  );
  const check = useLatestCheck<Draft, CashTransferPreview, TransferError>(
    draft,
    preview,
    logFailure,
  );
  const problem = useMemo<CashTransferRefusal | null>(() => {
    if (check.failed) return { message: CHECK_FAILED, onAmount: false };
    if (check.error === null) return null;
    return cashTransferErrorToI18n(check.error);
  }, [check.failed, check.error]);
  const shown = refusal ?? problem;

  const handleChange = useCallback((field: keyof CashTransferFormData, value: string) => {
    if (field !== "note") setRefusal(null);
    if (field === "rate") {
      setRateTyped(true);
      setStoredRate("typed");
    }
    // A rate typed for one account is not another's: the stored rate is read again.
    if (field === "toAccountId") {
      setRateTyped(false);
      setStoredRate("loading");
    }
    setFormData((prev) => ({
      ...prev,
      [field]: value,
      ...(field === "toAccountId" ? { rate: "" } : {}),
    }));
  }, []);

  const handleSubmit = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      // Saving follows the preview: without a clean answer there is nothing to record.
      if (draft === null || check.data === null) return;
      setRefusal(null);
      setIsSubmitting(true);
      try {
        const note = formData.note || null;
        const result =
          "transfer_id" in draft
            ? await accountDetailsGateway.correctCashTransfer({ ...draft, note })
            : await accountDetailsGateway.recordCashTransfer({ ...draft, note });
        if (result.status === "error") {
          logger.error("[useCashTransfer] cash transfer refused", { error: result.error });
          setRefusal(cashTransferErrorToI18n(result.error));
          return;
        }
        if (!editMode) setLastOperationDate(accountId, draft.date);
        showSnackbar(t("transfer.recorded"), "success");
        onSubmitSuccess?.();
      } finally {
        setIsSubmitting(false);
      }
    },
    [draft, check.data, formData.note, editMode, accountId, showSnackbar, t, onSubmitSuccess],
  );

  return {
    formData,
    destination,
    betweenCurrencies,
    storedRate,
    /** What the core answered for the transfer as typed; null until it answers ok. */
    preview: check.data,
    /** #1200 — a refusal of the amount, stated under it (TRF-071). */
    amountError: shown?.onAmount ? shown.message : null,
    error: shown && !shown.onAmount ? shown.message : null,
    isSubmitting,
    isFormValid: draft !== null && check.data !== null,
    handleChange,
    handleSubmit,
  };
}
