import type { BackupError, BackupReport, BackupSummary, KeptCopy } from "@/bindings";
import { formatIsoDateLong, formatIsoDateTimeLong } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";
import { lastPart } from "../shared/presenter";

/** BAK-013 — the file a save wrote. */
export function backupSavedMessage(report: BackupReport): I18nMessage {
  return { key: "settings.backup.saved", vars: { name: lastPart(report.written_to) } };
}

/** F27 — a save or a restore refused: nothing was written, or nothing changed (BAK-022). */
export function backupErrorToI18n(error: BackupError): I18nMessage {
  switch (error.code) {
    case "FolderUnavailable":
      return { key: "settings.backup.failed.folder_unavailable" };
    case "WriteFailed":
      return { key: "settings.backup.failed.write_failed" };
    case "Unreadable":
      return { key: "settings.backup.failed.unreadable" };
    case "NewerVersion":
      return error.version === null
        ? { key: "settings.backup.failed.newer_version_unknown" }
        : { key: "settings.backup.failed.newer_version", vars: { version: error.version } };
    case "CopyGone":
      return { key: "settings.backup.failed.copy_gone" };
    case "NotCopied":
      return { key: "settings.backup.failed.not_copied" };
    case "NotPutAside":
      return { key: "settings.backup.failed.not_put_aside" };
    case "NotReplaced":
      return { key: "settings.backup.failed.not_replaced" };
    case "DatabaseError":
      return { key: "settings.backup.failed.database_error" };
    default: {
      const _exhaustive: never = error;
      return _exhaustive;
    }
  }
}

/** BAK-030 — a kept copy as the list names it: where it comes from, its version, its date. */
export function keptCopyLines(
  copy: KeptCopy,
  locale: string,
): { title: I18nMessage; detail: I18nMessage } {
  const version: I18nMessage =
    copy.app_version === null
      ? { key: "settings.backup.version_unknown" }
      : { key: "settings.backup.version", vars: { version: copy.app_version } };
  const date = formatIsoDateTimeLong(copy.made_at, locale);
  if (copy.origin === "BeforeUpdate") {
    return {
      title: version,
      detail: { key: "settings.backup.copied_before_update", vars: { date } },
    };
  }
  return {
    title: { key: "settings.backup.put_aside_title" },
    detail:
      copy.app_version === null
        ? { key: "settings.backup.put_aside_detail_unknown", vars: { date } }
        : { key: "settings.backup.put_aside_detail", vars: { version: copy.app_version, date } },
  };
}

/** One line of the comparison; a `null` value is one the portfolio does not give. */
export interface ComparisonRow {
  id: "version" | "accounts" | "transactions" | "latest_transaction";
  inPlace: string | null;
  restored: string | null;
}

/** BAK-020 — what tells the portfolio in place from the one that would replace it. */
export function comparisonRows(
  inPlace: BackupSummary,
  restored: BackupSummary,
  locale: string,
): ComparisonRow[] {
  const count = (value: number) => new Intl.NumberFormat(locale).format(value);
  const day = (date: string | null) => (date === null ? null : formatIsoDateLong(date, locale));
  return [
    { id: "version", inPlace: inPlace.app_version, restored: restored.app_version },
    { id: "accounts", inPlace: count(inPlace.accounts), restored: count(restored.accounts) },
    {
      id: "transactions",
      inPlace: count(inPlace.transactions),
      restored: count(restored.transactions),
    },
    {
      id: "latest_transaction",
      inPlace: day(inPlace.latest_transaction),
      restored: day(restored.latest_transaction),
    },
  ];
}

/** BAK-027 — the AI agents a restore disconnects; `null` when none is connected. */
export function agentsDisconnectedMessage(agents: string[], locale: string): I18nMessage | null {
  if (agents.length === 0) return null;
  const names = new Intl.ListFormat(locale, { type: "conjunction" }).format(agents);
  return { key: "settings.backup.restore_dialog.agents", vars: { names, count: agents.length } };
}
