import type { AccountError } from "@/bindings";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import type { I18nMessage } from "@/ui/format/i18n";

/** MKT-237 — why a split could not be marked as handled, or its mark removed. */
export function splitMarkErrorToI18n(err: AccountError): I18nMessage {
  switch (err.code) {
    case "ArchivedAccount":
      return archivedAccountToI18n(err);
    case "SplitNotUnrecorded":
    case "SplitNotMarked":
    case "AccountNotFound":
    case "InvalidDate":
    case "DatabaseError":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}
