import type { AccountError } from "@/bindings";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import type { I18nMessage } from "@/ui/format/i18n";
import { fractionRefusalToI18n } from "../shared/recordingErrors";

/**
 * F27 / FRA-011 — a Fraction recorded alone refused, in the Fraction form's words: an
 * oversell says both quantities; the two holding-internal codes that never reach the wire
 * fall back to `error.Unknown`.
 */
export function fractionErrorToI18n(err: AccountError): I18nMessage {
  return fractionRefusalToI18n(err, (refused) => {
    if (refused.code === "ArchivedAccount") return archivedAccountToI18n(refused);
    if (refused.code === "NegativeQuantity" || refused.code === "NegativeAveragePrice") {
      return { key: "error.Unknown" };
    }
    return { key: `error.${refused.code}` };
  });
}
