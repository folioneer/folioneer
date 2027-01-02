import type { AccountError, ShareExchangeError, TransferError, WriteOffError } from "@/bindings";
import { formatExactQuantity } from "@/lib/shownFigures";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import { formatIsoDateNumeric } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";
import { insufficientCashMessage } from "./incomeErrors";

/** A write-off refusal (WOF-055): its message and whether it shows under the quantity. */
export interface WriteOffRefusal {
  message: I18nMessage;
  onQuantity: boolean;
}

/**
 * F27 — Maps the write-off surfaces to an i18n message (WOF-055): the create path
 * (`WriteOffError`) and the edit path (`AccountError`, via `correct_write_off`). A refusal
 * for lack of units shows under the quantity, naming what was held of `reference` on
 * `isoDate`; the holding-internal codes that never reach the wire fall back to
 * `error.Unknown`.
 */
export function writeOffErrorToI18n(
  err: WriteOffError | AccountError,
  reference: string,
  isoDate: string,
  locale: string,
): WriteOffRefusal {
  const takenOut = takeOutRefusal(err, reference, isoDate, locale);
  if (takenOut) return { message: takenOut, onQuantity: true };
  switch (err.code) {
    case "QuantityNotPositive":
    case "QuantityOutOfRange":
      return { message: { key: `error.${err.code}` }, onQuantity: true };
    case "ArchivedAsset":
      return { message: { key: "write_off.error_archived" }, onQuantity: false };
    case "NegativeQuantity":
    case "NegativeAveragePrice":
      return { message: { key: "error.Unknown" }, onQuantity: false };
    case "ArchivedAccount":
      return { message: archivedAccountToI18n(err), onQuantity: false };
    default:
      return { message: { key: `error.${err.code}` }, onQuantity: false };
  }
}

/** TRF-055 — a refusal of the transfer form, and whether it shows under the quantity sent. */
export interface TransferRefusal {
  message: I18nMessage;
  onQuantity: boolean;
}

/**
 * F27 / TRF-055 — maps a refused transfer, recorded or corrected, to its message. A refusal
 * for lack of units shows under the quantity sent with the wording of SEL-046, naming what
 * was held of `reference` on `isoDate`; the codes the form never meets fall back to the
 * generic message for their code.
 */
export function transferErrorToI18n(
  err: TransferError,
  reference: string,
  isoDate: string,
  locale: string,
): TransferRefusal {
  const takenOut = takeOutRefusal(err, reference, isoDate, locale);
  if (takenOut) return { message: takenOut, onQuantity: true };
  switch (err.code) {
    case "QuantityNotPositive":
    case "QuantityOutOfRange":
      return { message: { key: `error.${err.code}` }, onQuantity: true };
    case "ArchivedAsset":
      return { message: { key: "transfer.error_archived" }, onQuantity: false };
    case "TransferToSameAccount":
    case "TransferReceivedAboveSent":
    case "TransferRateNotOne":
    case "TransferOfCash":
    case "TransferNotFound":
      return { message: { key: `transfer.error_${err.code}` }, onQuantity: false };
    case "TransferRateMissing":
      return {
        message: {
          key: "transfer.error_TransferRateMissing",
          vars: { from: err.from_currency, to: err.to_currency },
        },
        onQuantity: false,
      };
    // TRF-073 / CSH-080 — a cash transfer that would leave an account short of cash.
    case "InsufficientCash":
      return {
        message: insufficientCashMessage(err),
        onQuantity: false,
      };
    case "NegativeQuantity":
    case "NegativeAveragePrice":
      return { message: { key: "error.Unknown" }, onQuantity: false };
    case "ArchivedAccount":
      return { message: archivedAccountToI18n(err), onQuantity: false };
    default:
      return { message: { key: `error.${err.code}` }, onQuantity: false };
  }
}

/**
 * F27 / window.md § share-exchange-form — maps a refused share exchange, previewed, recorded
 * or corrected, to its message. A refusal for lack of units shows under the quantity given up
 * with the wording of SEL-046; the codes the form never meets fall back to the generic
 * message for their code.
 */
export function shareExchangeErrorToI18n(
  err: ShareExchangeError,
  reference: string,
  isoDate: string,
  locale: string,
): TransferRefusal {
  const takenOut = takeOutRefusal(err, reference, isoDate, locale);
  if (takenOut) return { message: takenOut, onQuantity: true };
  switch (err.code) {
    case "QuantityNotPositive":
    case "QuantityOutOfRange":
      return { message: { key: `error.${err.code}` }, onQuantity: true };
    case "ArchivedAsset":
    case "ShareExchangeOfCash":
    case "ShareExchangeSameAsset":
    case "ShareExchangeRateNotOne":
    case "ShareExchangeRateWithoutCash":
    case "ShareExchangeRateWithoutValue":
    case "ShareExchangeValueMissing":
    case "ShareExchangeCashConvertsToNothing":
    case "ShareExchangeValueConvertsToNothing":
    case "ShareExchangeNotFound":
      return { message: { key: `share_exchange.error_${err.code}` }, onQuantity: false };
    // SHX-030 / CSH-080 — a correction that would leave a later debit short of cash.
    case "InsufficientCash":
      return {
        message: insufficientCashMessage(err),
        onQuantity: false,
      };
    case "ShareExchangeRateMissing":
      return {
        message: {
          key: "share_exchange.error_ShareExchangeRateMissing",
          vars: { from: err.from_currency, to: err.to_currency },
        },
        onQuantity: false,
      };
    // SHX-010B / SHX-030B — the spin-off's refusals.
    case "SpinOffPercentageOutOfRange":
    case "SpinOffWithCash":
    case "SpinOffWithQuantityGiven":
    case "SpinOffPercentageWithoutSpinOff":
    case "ShareExchangeKindChanged":
      return { message: { key: `share_exchange.error_${err.code}` }, onQuantity: false };
    // PartOfShareExchange answers a part corrected alone (SHX-031), never this form.
    case "PartOfShareExchange":
    case "NegativeQuantity":
    case "NegativeAveragePrice":
      return { message: { key: "error.Unknown" }, onQuantity: false };
    case "ArchivedAccount":
      return { message: archivedAccountToI18n(err), onQuantity: false };
    default:
      return { message: { key: `error.${err.code}` }, onQuantity: false };
  }
}

/**
 * SEL-046 / WOF-055 — the refusal of a sale or a write-off for lack of units, recorded or
 * corrected, as it shows under the quantity: what was held of `reference` on `isoDate`, or
 * that a later transaction would be left short; null for any other refusal. Each feature that takes
 * units out has its own copy (DEBT-008); a change here is made there too.
 */
export function takeOutRefusal(
  error: { code: string; available?: string },
  reference: string,
  isoDate: string,
  locale: string,
): I18nMessage | null {
  const date = formatIsoDateNumeric(isoDate, locale);
  switch (error.code) {
    case "Oversell":
      if (error.available === undefined) return null;
      return {
        key: "transaction.error_over_held_on",
        vars: { held: formatExactQuantity(error.available), reference, date },
      };
    case "ClosedPosition":
      return { key: "transaction.error_none_held_on", vars: { reference, date } };
    case "CascadingOversell":
      return { key: "transaction.error_later_left_short" };
    default:
      return null;
  }
}
