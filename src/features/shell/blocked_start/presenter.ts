import type { BackupSummary, KeptCopy, RestoredAtStart } from "@/bindings";
import {
  formatIsoDateLong,
  formatIsoDateTimeDayLong,
  formatIsoDateTimeLong,
} from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";

/** A text that names a version, or its form for a version that is not known. */
export function naming(
  key: string,
  version: string | null,
  vars: Record<string, string> = {},
): I18nMessage {
  return version === null ? { key: `${key}_unknown`, vars } : { key, vars: { ...vars, version } };
}

/** One line of what a copy holds; a `null` value is one it does not give. */
export interface HeldRow {
  id: "copied_at" | "accounts" | "transactions" | "latest_transaction";
  label: string;
  value: string | null;
}

/** UPD-041, BAK-029 — what would take the portfolio's place; `copy` is null for a backup file. */
export function heldRows(holds: BackupSummary, copy: KeptCopy | null, locale: string): HeldRow[] {
  const count = (value: number) => new Intl.NumberFormat(locale).format(value);
  const rows: HeldRow[] = [
    {
      id: "accounts",
      label: "settings.backup.restore_dialog.row_accounts",
      value: count(holds.accounts),
    },
    {
      id: "transactions",
      label: "settings.backup.restore_dialog.row_transactions",
      value: count(holds.transactions),
    },
    {
      id: "latest_transaction",
      label: "settings.backup.restore_dialog.row_latest_transaction",
      value:
        holds.latest_transaction === null
          ? null
          : formatIsoDateLong(holds.latest_transaction, locale),
    },
  ];
  if (copy === null) return rows;
  return [
    {
      id: "copied_at",
      label: "blocked_start.copied_at",
      value: formatIsoDateTimeLong(copy.made_at, locale),
    },
    ...rows,
  ];
}

/** UPD-047 — what the restarted application says of the restore. */
export function restoredMessage(restored: RestoredAtStart, locale: string): I18nMessage {
  if (restored.copied_at === null) return { key: "blocked_start.restored_file" };
  return naming("blocked_start.restored_copy", restored.left_by, {
    date: formatIsoDateTimeDayLong(restored.copied_at, locale),
  });
}
