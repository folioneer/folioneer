import type { AccountError } from "@/bindings";
import type { I18nMessage } from "@/ui/format/i18n";

/** F27 — why the account could not be unarchived (ACC-063B). */
export function unarchiveErrorToI18n(err: AccountError): I18nMessage {
  switch (err.code) {
    case "AccountNotFound":
    case "DatabaseError":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}
