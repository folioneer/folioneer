import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { BackupSummary, KeptCopy, OfferedCopy, RestoreSource } from "@/bindings";
import { backupErrorToI18n } from "@/features/settings/backup/presenter";
import { pickBackupFile } from "@/features/settings/gateway";
import { logger } from "@/lib/logger";
import type { I18nMessage } from "@/ui/format/i18n";
import { getOfferedCopy, readRestoreAtStart, restoreAtStart } from "../gateway";

/** What the user is asked to confirm; `copy` is null for a backup file. */
export interface AskedAtStart {
  source: RestoreSource;
  holds: BackupSummary;
  copy: KeptCopy | null;
}

/**
 * UPD-040, UPD-041, BAK-029 — a portfolio too recent: the copy offered, a backup file chosen
 * instead, and the restore once confirmed, after which the application restarts by itself.
 */
export function useTooRecentStart() {
  const { t } = useTranslation();
  // `undefined` until the copies are read; `null` when none is offered.
  const [offered, setOffered] = useState<OfferedCopy | null | undefined>(undefined);
  // Why the copies could not be read; whether there is one is then not known (BAK-034).
  const [copiesUnread, setCopiesUnread] = useState<I18nMessage | null>(null);
  const [asked, setAsked] = useState<AskedAtStart | null>(null);
  const [work, setWork] = useState<"reading" | "restoring" | null>(null);
  const [error, setError] = useState<I18nMessage | null>(null);

  useEffect(() => {
    let cancelled = false;
    const unreadable = (message: I18nMessage) => {
      if (cancelled) return;
      setOffered(null);
      setCopiesUnread(message);
    };
    const copiesUnreadable: I18nMessage = { key: "settings.backup.failed.copies_unreadable" };
    getOfferedCopy()
      .then((result) => {
        if (result.status === "error") {
          logger.error("[BlockedStart] the copies are unreadable", { code: result.error.code });
          // BAK-034 — this computer has no room to read them: nothing is wrong with them.
          unreadable(
            result.error.code === "NotCopied" ? backupErrorToI18n(result.error) : copiesUnreadable,
          );
        } else if (!cancelled) {
          setOffered(result.data);
        }
      })
      .catch((thrown) => {
        logger.error("[BlockedStart] reading the copies threw", { error: thrown });
        unreadable(copiesUnreadable);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const askCopy = useCallback(() => {
    if (!offered) return;
    setError(null);
    setAsked({
      source: { kind: "KeptCopy", id: offered.copy.id },
      holds: offered.holds,
      copy: offered.copy,
    });
  }, [offered]);

  const askFile = useCallback(async () => {
    setError(null);
    setWork("reading");
    try {
      const path = await pickBackupFile(t("settings.backup.file_kind"));
      if (path === null) return;
      const source: RestoreSource = { kind: "File", path };
      const result = await readRestoreAtStart(source);
      if (result.status === "error") {
        logger.warn("[BlockedStart] file refused", { code: result.error.code });
        setError(backupErrorToI18n(result.error));
        return;
      }
      setAsked({ source, holds: result.data, copy: null });
    } catch (thrown) {
      logger.error("[BlockedStart] reading the file threw", { error: thrown });
      setError({ key: "settings.backup.failed.unreadable" });
    } finally {
      setWork(null);
    }
  }, [t]);

  const cancel = useCallback(() => setAsked(null), []);

  const confirm = useCallback(async () => {
    if (asked === null) return;
    setWork("restoring");
    try {
      const result = await restoreAtStart(asked.source);
      // Restored: the application restarts, and the dialog stays until it does.
      if (result.status === "ok") return;
      logger.warn("[BlockedStart] restore refused", { code: result.error.code });
      setError(backupErrorToI18n(result.error));
    } catch (thrown) {
      logger.error("[BlockedStart] restoring threw", { error: thrown });
      setError({ key: "settings.backup.failed.not_replaced" });
    }
    setAsked(null);
    setWork(null);
  }, [asked]);

  return {
    offered,
    noCopy: offered === null && copiesUnread === null,
    asked,
    work,
    error: error ?? copiesUnread,
    askCopy,
    askFile,
    cancel,
    confirm,
  };
}
