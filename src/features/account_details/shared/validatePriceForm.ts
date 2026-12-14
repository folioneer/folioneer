import { decimalToNumber } from "@/lib/microUnits";
import { todayIso } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";

/** MKT-021, MKT-022 — what a form that writes a price says of its price and its date. */
export interface PriceFormCheck {
  /** Both fields are filled in and valid. */
  isValid: boolean;
  /** What is wrong with the price, when it is filled in. */
  priceError: I18nMessage | null;
  /** What is wrong with the date, when it is filled in. */
  dateError: I18nMessage | null;
}

function priceMessage(price: string): I18nMessage | null {
  const n = decimalToNumber(price);
  if (!Number.isFinite(n) || n <= 0) return { key: "price_modal.error_price_not_positive" };
  return null;
}

/** Whether a day is written `YYYY-MM-DD` and exists: 31 February does not. */
function isCalendarDate(date: string): boolean {
  return todayIso(new Date(`${date}T12:00:00`)) === date;
}

function dateMessage(date: string): I18nMessage | null {
  if (!isCalendarDate(date)) return { key: "price_modal.error_invalid_date" };
  if (date > todayIso()) return { key: "price_modal.error_future_date" };
  return null;
}

/** An empty field is not valid yet, and says nothing. */
export function checkPriceForm(price: string, date: string): PriceFormCheck {
  const priceError = price.length > 0 ? priceMessage(price) : null;
  const dateError = date.length > 0 ? dateMessage(date) : null;
  const isValid = price.length > 0 && date.length > 0 && priceError === null && dateError === null;
  return { isValid, priceError, dateError };
}
