import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ShareExchangeDTO, ShareExchangeError, ShareExchangeView } from "@/bindings";
import { getLastOperationDate, setLastOperationDate } from "@/lib/lastOperationDateStorage";
import { logger } from "@/lib/logger";
import {
  addQuantities,
  compareQuantities,
  decimalToMicro,
  decimalToNumber,
  decimalToQuantity,
  isPositiveQuantity,
} from "@/lib/microUnits";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { useLatestCheck } from "@/ui/hooks/useLatestCheck";
import { accountDetailsGateway } from "../gateway";
import { useFractionPart } from "../shared/fraction/useFractionPart";
import { shareExchangeErrorToI18n, type TransferRefusal } from "../shared/takeOutErrors";
import { validateAmount, validateDate } from "../shared/validateCashForm";

/** The holding an exchange gives up (window.md § share-exchange-form). */
export interface ShareExchangeTarget {
  assetId: string;
  assetName: string;
  assetReference: string;
  /** The asset's currency: the cash paid's (SHX-010). */
  assetCurrency: string;
  /** What the account holds of it today, as decimal text. */
  heldQuantity: string;
  averagePriceMicro: number | null;
  accountName: string;
  accountCurrency: string;
}

/** An asset offered as received; the core refuses one that cannot be (SHX-010). */
export interface ReceivableAsset {
  id: string;
  name: string;
  reference: string;
  currency: string;
}

/** Edit-mode context (SHX-030): the exchange corrected; its account and assets are fixed. */
export interface ShareExchangeEditMode {
  shareExchangeId: string;
  assetReceivedId: string;
  initialDate: string;
  /** The figures as field decimals; an empty string where the exchange has none. */
  initialGiven: string;
  initialReceived: string;
  initialValue: string;
  initialValueRate: string;
  initialCash: string;
  initialCashRate: string;
  /** The quantity given up as decimal text, counted back into what is held. */
  initialGivenQuantity: string;
  initialNote: string;
  /** SHX-030B — a spin-off stays one. */
  initialSpinOff: boolean;
  /** SHX-030A — the spin-off's percentage as a field decimal; empty without one. */
  initialPercentage: string;
}

interface UseShareExchangeProps {
  accountId: string;
  target: ShareExchangeTarget;
  receivable: ReceivableAsset[];
  onSubmitSuccess?: () => void;
  editMode?: ShareExchangeEditMode;
}

export interface ShareExchangeFormData {
  date: string;
  assetReceivedId: string;
  given: string;
  received: string;
  value: string;
  valueRate: string;
  hasCash: boolean;
  cash: string;
  cashRate: string;
  note: string;
  /** SHX-010B — a spin-off: the original kept. */
  spinOff: boolean;
  /** SHX-010B — the percentage of the original's cost moved, in percent. */
  percentage: string;
}

/** A figure typed in a field, in micro-units; null when it is no positive figure. */
function positiveMicro(value: string): number | null {
  if (validateAmount(value) !== null) return null;
  const micro = decimalToMicro(value);
  return micro > 0 ? micro : null;
}

/** A figure as typed: digits, an optional point and sign. */
const FIGURE = /^[+-]?(\d+\.?\d*|\.\d+)$/;

/** A quantity typed in a field; null when it is no positive figure. */
function positiveQuantity(value: string): string | null {
  if (validateAmount(value) !== null) return null;
  const quantity = decimalToQuantity(value);
  return isPositiveQuantity(quantity) ? quantity : null;
}

/** An optional figure: null when empty, undefined when typed but no positive figure. */
function optionalMicro(value: string): number | null | undefined {
  if (value.trim() === "") return null;
  return positiveMicro(value) ?? undefined;
}

/**
 * SHX-010B / F32 — a spin-off's percentage as typed, in millionths of a percent, for the core
 * to judge; null when empty, undefined when no figure.
 */
function typedPercentage(value: string): number | null | undefined {
  if (value.trim() === "") return null;
  return Number.isFinite(decimalToNumber(value)) ? decimalToMicro(value) : undefined;
}

export function useShareExchange({
  accountId,
  target,
  receivable,
  onSubmitSuccess,
  editMode,
}: UseShareExchangeProps) {
  const { t, i18n } = useTranslation();
  const showSnackbar = useSnackbar();

  const [formData, setFormData] = useState<ShareExchangeFormData>(() => ({
    date: editMode?.initialDate ?? getLastOperationDate(accountId),
    assetReceivedId: editMode?.assetReceivedId ?? "",
    // The whole holding by default: a merger takes every share.
    given: editMode?.initialGiven ?? target.heldQuantity,
    received: editMode?.initialReceived ?? "",
    value: editMode?.initialValue ?? "",
    valueRate: editMode?.initialValueRate ?? "",
    hasCash: (editMode?.initialCash ?? "") !== "",
    cash: editMode?.initialCash ?? "",
    cashRate: editMode?.initialCashRate ?? "",
    note: editMode?.initialNote ?? "",
    spinOff: editMode?.initialSpinOff ?? false,
    percentage: editMode?.initialPercentage ?? "",
  }));
  const [refusal, setRefusal] = useState<TransferRefusal | null>(null);
  // SHX-030 — a correction's value, filled from the exchange, follows a moved date until typed.
  const [valueTyped, setValueTyped] = useState(false);
  const [isSubmitting, setIsSubmitting] = useState(false);
  // FRA-024 — a fraction of the shares received sold for cash, when recording (a correction
  // carries none, FRA-031); the shares received are then those delivered (FRA-024A).
  const fraction = useFractionPart(formData.date);

  const assetReceived = receivable.find((a) => a.id === formData.assetReceivedId) ?? null;
  const withFraction = !editMode && assetReceived !== null && fraction.data.sold;
  const valueBetweenCurrencies =
    assetReceived !== null && assetReceived.currency !== target.accountCurrency;
  const cashBetweenCurrencies = target.assetCurrency !== target.accountCurrency;

  // When correcting, the quantity the exchange gave up counts back into what is held.
  const heldQuantity = addQuantities(target.heldQuantity, editMode?.initialGivenQuantity ?? "0");
  const given = useMemo(() => positiveQuantity(formData.given), [formData.given]);
  // FRA-024A — with a fraction, the shares delivered may be none: any figure is sent, the
  // core judging a negative one (F32).
  const received = useMemo(
    () =>
      withFraction
        ? FIGURE.test(formData.received.trim())
          ? decimalToQuantity(formData.received)
          : null
        : positiveQuantity(formData.received),
    [withFraction, formData.received],
  );
  const overHolding =
    !formData.spinOff && given !== null && compareQuantities(given, heldQuantity) > 0;

  // The figures as the core takes them (SHX-010, SHX-011); null while one is missing or wrong.
  const dto = useMemo<ShareExchangeDTO | null>(() => {
    // SHX-010B — a spin-off gives up nothing: its quantity given is not asked.
    if (assetReceived === null || received === null || overHolding) return null;
    if (!formData.spinOff && given === null) return null;
    const percentage = formData.spinOff ? typedPercentage(formData.percentage) : null;
    if (percentage === undefined) return null;
    if (validateDate(formData.date) !== null) return null;
    const value = optionalMicro(formData.value);
    const valueRate = valueBetweenCurrencies ? optionalMicro(formData.valueRate) : null;
    const withCash = formData.hasCash && !formData.spinOff;
    const cash = withCash ? positiveMicro(formData.cash) : null;
    const cashRate = withCash && cashBetweenCurrencies ? optionalMicro(formData.cashRate) : null;
    if (value === undefined || valueRate === undefined || cashRate === undefined) return null;
    if (withCash && cash === null) return null;
    if (withFraction && fraction.dto === undefined) return null;
    // F32 — a missing rate, or a rate without its value, is sent as typed: the core refuses it
    // (SHX-010, SHX-011) and the preview says why.
    return {
      account_id: accountId,
      asset_given_id: target.assetId,
      asset_received_id: assetReceived.id,
      date: formData.date,
      quantity_given: formData.spinOff ? "" : (given ?? ""),
      quantity_received: received,
      cash_paid: cash,
      cash_rate: cashRate,
      value_received: value,
      value_rate: valueRate,
      note: formData.note || null,
      spin_off: formData.spinOff,
      spin_off_percentage: percentage,
      fraction: withFraction ? (fraction.dto ?? null) : null,
    };
  }, [
    withFraction,
    fraction.dto,
    accountId,
    target.assetId,
    assetReceived,
    given,
    received,
    overHolding,
    formData,
    valueBetweenCurrencies,
    cashBetweenCurrencies,
  ]);

  // SHX-052 — the summary is the core's preview of what recording would make; a correction is
  // not previewed. The note changes nothing the preview shows.
  const previewRequest = useMemo(
    () => (editMode || dto === null ? null : { ...dto, note: null }),
    [editMode, dto],
  );
  const logFailure = useCallback(
    (cause: unknown) => logger.error("[useShareExchange] the preview failed", { error: cause }),
    [],
  );
  const preview = useLatestCheck<ShareExchangeDTO, ShareExchangeView, ShareExchangeError>(
    previewRequest,
    accountDetailsGateway.previewShareExchange,
    logFailure,
  );

  const shownRefusal = useMemo<TransferRefusal | null>(
    () =>
      refusal ??
      (preview.error
        ? shareExchangeErrorToI18n(
            preview.error,
            target.assetReference,
            formData.date,
            i18n.language,
          )
        : null),
    [refusal, preview.error, target.assetReference, formData.date, i18n.language],
  );

  const isFormValid = dto !== null && shownRefusal === null;

  const handleChange = useCallback(
    <K extends keyof ShareExchangeFormData>(field: K, value: ShareExchangeFormData[K]) => {
      if (field !== "note") setRefusal(null);
      if (field === "value" || field === "valueRate") setValueTyped(true);
      setFormData((prev) => {
        const next = { ...prev, [field]: value };
        // SHX-030 / SHX-011A — a date moved with no value typed reads the new date's price.
        if (field === "date" && editMode && !valueTyped) {
          next.value = "";
          next.valueRate = "";
        }
        return next;
      });
    },
    [editMode, valueTyped],
  );

  const handleSubmit = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      if (dto === null || !isFormValid) return;
      setRefusal(null);
      setIsSubmitting(true);
      try {
        const result = editMode
          ? await accountDetailsGateway.correctShareExchange({
              share_exchange_id: editMode.shareExchangeId,
              date: dto.date,
              quantity_given: dto.quantity_given,
              quantity_received: dto.quantity_received,
              cash_paid: dto.cash_paid,
              cash_rate: dto.cash_rate,
              value_received: dto.value_received,
              value_rate: dto.value_rate,
              note: dto.note,
              spin_off: dto.spin_off,
              spin_off_percentage: dto.spin_off_percentage,
            })
          : await accountDetailsGateway.recordShareExchange(dto);
        if (result.status === "error") {
          logger.error("[useShareExchange] share exchange refused", { error: result.error });
          setRefusal(
            shareExchangeErrorToI18n(
              result.error,
              target.assetReference,
              formData.date,
              i18n.language,
            ),
          );
          return;
        }
        if (!editMode) setLastOperationDate(accountId, formData.date);
        showSnackbar(
          t(
            editMode
              ? "share_exchange.corrected"
              : formData.spinOff
                ? "share_exchange.recorded_spin_off"
                : "share_exchange.recorded",
          ),
          "success",
        );
        onSubmitSuccess?.();
      } finally {
        setIsSubmitting(false);
      }
    },
    [
      accountId,
      dto,
      isFormValid,
      editMode,
      target.assetReference,
      formData.date,
      formData.spinOff,
      t,
      i18n.language,
      showSnackbar,
      onSubmitSuccess,
    ],
  );

  return {
    formData,
    fraction: fraction.data,
    handleFractionChange: fraction.handleChange,
    withFraction,
    assetReceived,
    valueBetweenCurrencies,
    cashBetweenCurrencies,
    heldQuantity,
    overHolding,
    // A percentage typed that is no figure: the core's bounds come with the preview (SHX-010B).
    percentageUnreadable:
      formData.spinOff &&
      formData.percentage.trim() !== "" &&
      typedPercentage(formData.percentage) === undefined,
    preview: preview.data,
    refusal: shownRefusal,
    isSubmitting,
    isFormValid,
    handleChange,
    handleSubmit,
  };
}
