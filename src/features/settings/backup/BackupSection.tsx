import { FolderOpen, Save } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { KeptCopy } from "@/bindings";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { keptCopyLines } from "./presenter";
import { RestoreDialog } from "./RestoreDialog";
import { useBackupSection } from "./useBackupSection";

interface KeptCopiesProps {
  copies: KeptCopy[];
  disabled: boolean;
  onRestore: (id: string) => void;
}

/** BAK-030 — the copies kept on this computer, each restored from its row. */
function KeptCopies({ copies, disabled, onRestore }: KeptCopiesProps) {
  const { t, i18n } = useTranslation();
  return (
    <div className="mt-2 flex flex-col gap-2">
      <h4 className="text-sm font-medium text-m3-on-surface">
        {t("settings.backup.copies_title")}
      </h4>
      <p className="text-sm text-m3-on-surface-variant">{t("settings.backup.copies_text")}</p>
      <ul id="settings-kept-copies" className="flex flex-col gap-2">
        {copies.map((copy, index) => {
          const { title, detail } = keptCopyLines(copy, i18n.language);
          const name = t(title.key, title.vars);
          return (
            <li
              key={copy.id}
              className="flex items-center gap-4 rounded-xl bg-m3-surface-container-low px-4 py-3"
            >
              <div className="min-w-0 flex-1">
                <p className="text-sm font-medium text-m3-on-surface">{name}</p>
                <p className="text-sm text-m3-on-surface-variant">{t(detail.key, detail.vars)}</p>
              </div>
              <Button
                id={`settings-restore-copy-${index}`}
                variant="outline"
                size="sm"
                disabled={disabled}
                aria-label={t("settings.backup.action_restore_copy_named", { name })}
                onClick={() => onRestore(copy.id)}
              >
                {t("settings.backup.action_restore_copy")}
              </Button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/**
 * BAK, #508 (the validated mock) — Settings › Your data's backup: save one, restore one from a
 * file or from a copy kept on this computer, and one line saying what happened. Stable ids per
 * F25: `settings-save-backup`, `settings-restore-file`, `settings-restore-copy-{n}`,
 * `settings-backup-outcome`, `settings-backup-demo`.
 */
export function BackupSection() {
  const { t } = useTranslation();
  const backup = useBackupSection();
  const { copies, work, outcome, asked, demoOpen } = backup;
  const disabled = demoOpen || work !== null;

  useEffect(() => {
    logger.info("[BackupSection] mounted");
  }, []);

  return (
    <section aria-labelledby="settings-backup-title" className="flex flex-col gap-3">
      <h3 id="settings-backup-title" className="text-sm font-medium text-m3-on-surface">
        {t("settings.backup.title")}
      </h3>
      <p className="text-sm text-m3-on-surface-variant">{t("settings.backup.description")}</p>
      <div className="flex flex-wrap gap-3">
        <Button
          id="settings-save-backup"
          icon={<Save size={16} />}
          onClick={() => void backup.save()}
          disabled={disabled}
          loading={work === "saving"}
        >
          {t("settings.backup.action_save")}
        </Button>
        <Button
          id="settings-restore-file"
          variant="outline"
          icon={<FolderOpen size={16} />}
          onClick={() => void backup.askRestoreFile()}
          disabled={disabled}
        >
          {t("settings.backup.action_restore_file")}
        </Button>
      </div>
      {demoOpen && (
        <p id="settings-backup-demo" className="text-sm text-m3-on-surface-variant">
          {t("settings.backup.in_the_demo")}
        </p>
      )}
      {outcome && (
        <p
          id="settings-backup-outcome"
          role={outcome.kind === "failed" ? "alert" : "status"}
          className={`text-sm ${outcome.kind === "failed" ? "text-m3-error" : "text-m3-on-surface"}`}
        >
          {t(outcome.message.key, outcome.message.vars)}
        </p>
      )}
      {copies.length > 0 && (
        <KeptCopies
          copies={copies}
          disabled={disabled}
          onRestore={(id) => void backup.askRestoreCopy(id)}
        />
      )}
      {asked && (
        <RestoreDialog
          comparison={asked.comparison}
          restoring={work === "restoring"}
          onCancel={backup.cancelRestore}
          onConfirm={() => void backup.confirmRestore()}
        />
      )}
    </section>
  );
}
