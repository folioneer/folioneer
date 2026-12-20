import type { AccountError } from "@/bindings";
import type { I18nMessage } from "./i18n";

/**
 * ACC-061 / ACC-061A — a write refused for an archived account: its name and, for a transfer,
 * which end of it the account is.
 */
export function archivedAccountToI18n(
  err: Extract<AccountError, { code: "ArchivedAccount" }>,
): I18nMessage {
  return {
    key: `error.ArchivedAccount${err.transfer_end ?? ""}`,
    vars: { account: err.account_name },
  };
}
