import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { KeptCopy, RestoreComparison, RestoreSource } from "@/bindings";
import { logger } from "@/lib/logger";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import type { I18nMessage } from "@/ui/format/i18n";
import {
  compareRestore,
  getKeptCopies,
  pickBackupFile,
  pickExportFolder,
  restorePortfolio,
  saveBackup,
} from "../gateway";
import { backupErrorToI18n, backupSavedMessage } from "./presenter";

/** #508 (the validated mock) — the one line saying what happened. */
export type BackupOutcome = { kind: "done" | "failed"; message: I18nMessage };

/** What the section is doing: its actions wait for the end. */
export type BackupWork = "saving" | "comparing" | "restoring" | null;

/** A restore the user is asked to confirm, with what they compare (BAK-020). */
export interface AskedRestore {
  source: RestoreSource;
  comparison: RestoreComparison;
}

/**
 * BAK, #508 (the validated mock) — Settings › Your data's backup: saving one, the copies kept on
 * this computer, and a restore, compared first and confirmed. After a restore the accounts page
 * shows behind Settings: the page it was opened over may be of an account that is gone.
 */
export function useBackupSection() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  // DEM-022 — neither a save nor a restore while the demo is open; the copies are still listed.
  const demoOpen = useAppStore(selectDemoOpen);
  const fetchFirstSteps = useAppStore((state) => state.fetchFirstSteps);
  const [copies, setCopies] = useState<KeptCopy[]>([]);
  const [work, setWork] = useState<BackupWork>(null);
  const [outcome, setOutcome] = useState<BackupOutcome | null>(null);
  const [asked, setAsked] = useState<AskedRestore | null>(null);

  const readCopies = useCallback(async ({ silent } = { silent: false }) => {
    const unreadable = () => {
      if (silent) return;
      setOutcome({ kind: "failed", message: { key: "settings.backup.failed.copies_unreadable" } });
    };
    try {
      const result = await getKeptCopies();
      if (result.status === "ok") {
        setCopies(result.data);
        return;
      }
      logger.error("[BackupSection] listing the copies failed", { code: result.error.code });
      unreadable();
    } catch (error) {
      logger.error("[BackupSection] listing the copies threw", { error });
      unreadable();
    }
  }, []);

  useEffect(() => {
    void readCopies();
  }, [readCopies]);

  /** Does `task` as `kind`; a call that throws ends as `failedKey`, never stuck. */
  const during = useCallback(
    async (kind: BackupWork, failedKey: string, task: () => Promise<void>) => {
      setOutcome(null);
      setWork(kind);
      try {
        await task();
      } catch (error) {
        logger.error("[BackupSection] threw", { work: kind, error });
        setOutcome({ kind: "failed", message: { key: failedKey } });
      } finally {
        setWork(null);
      }
    },
    [],
  );

  const save = useCallback(
    () =>
      during("saving", "settings.backup.failed.write_failed", async () => {
        const folder = await pickExportFolder();
        if (folder === null) return;
        const result = await saveBackup(folder);
        if (result.status === "error") {
          logger.warn("[BackupSection] save failed", { code: result.error.code });
          setOutcome({ kind: "failed", message: backupErrorToI18n(result.error) });
          return;
        }
        logger.info("[BackupSection] saved");
        setOutcome({ kind: "done", message: backupSavedMessage(result.data) });
        // FST-014 — the backup step is done.
        void fetchFirstSteps();
      }),
    [during, fetchFirstSteps],
  );

  const compare = useCallback(async (source: RestoreSource) => {
    const result = await compareRestore(source);
    if (result.status === "error") {
      logger.warn("[BackupSection] restore refused", { code: result.error.code });
      setOutcome({ kind: "failed", message: backupErrorToI18n(result.error) });
      return;
    }
    setAsked({ source, comparison: result.data });
  }, []);

  const askRestoreFile = useCallback(
    () =>
      during("comparing", "settings.backup.failed.unreadable", async () => {
        const path = await pickBackupFile(t("settings.backup.file_kind"));
        if (path !== null) await compare({ kind: "File", path });
      }),
    [during, compare, t],
  );

  const askRestoreCopy = useCallback(
    (id: string) =>
      during("comparing", "settings.backup.failed.unreadable", () =>
        compare({ kind: "KeptCopy", id }),
      ),
    [during, compare],
  );

  const cancelRestore = useCallback(() => setAsked(null), []);

  const confirmRestore = useCallback(async () => {
    if (asked === null) return;
    await during("restoring", "settings.backup.failed.not_replaced", async () => {
      const result = await restorePortfolio(asked.source);
      if (result.status === "error") {
        logger.warn("[BackupSection] restore failed", { code: result.error.code });
        setOutcome({ kind: "failed", message: backupErrorToI18n(result.error) });
        return;
      }
      logger.info("[BackupSection] restored");
      setOutcome({
        kind: "done",
        message: {
          key: result.data.put_aside
            ? "settings.backup.restored_put_aside"
            : "settings.backup.restored",
        },
      });
      // Reading the list again never hides that the portfolio was restored.
      await readCopies({ silent: true });
      void navigate({ to: "/accounts" });
    });
    setAsked(null);
  }, [asked, during, navigate, readCopies]);

  return {
    copies,
    work,
    outcome,
    asked,
    demoOpen,
    save,
    askRestoreFile,
    askRestoreCopy,
    cancelRestore,
    confirmRestore,
  };
}
