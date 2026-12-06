import type { CurrencyError, DemoError, RateHistoryBackfillError } from "@/bindings";

/** F27 — the message of a demo that did not open (DEM-011, DEM-019, DEM-019A) or of a setting
 * the core refused (ACC-041C, FXR-123), as Settings words them. */
export function welcomeErrorKey(error: DemoError | CurrencyError): string {
  switch (error.code) {
    case "NotAvailable":
      return "settings.demo.not_available";
    case "AlreadyOpen":
      return "settings.demo.already_open";
    case "NotOpen":
    case "Unreadable":
      return "settings.demo.unreadable";
    case "InvalidDateFormat":
    case "NotPositive":
    case "RateOutOfRange":
    case "NonFinite":
    case "DateInFuture":
    case "InvalidCurrency":
    case "InvalidCountry":
    case "IdentityPair":
    case "RateNotFound":
    case "ProviderUnreachable":
    case "DatabaseError":
      return `error.currency.${error.code}`;
    default: {
      const _exhaustive: never = error;
      return _exhaustive;
    }
  }
}

/** FXR-131 — a failed fetch of the new currency's rate histories. */
export function rateHistoryErrorKey(error: RateHistoryBackfillError): string {
  return `error.currency.${error.code}`;
}
