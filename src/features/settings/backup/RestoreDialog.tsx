import { Unplug } from "lucide-react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import type { RestoreComparison } from "@/bindings";
import { Button } from "@/ui/components/button/Button";
import { Dialog } from "@/ui/components/modal/Dialog";
import { agentsDisconnectedMessage, type ComparisonRow, comparisonRows } from "./presenter";

interface RestoreDialogProps {
  comparison: RestoreComparison;
  restoring: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}

/** What a row says when the portfolio does not give the value. */
const ABSENT: Record<ComparisonRow["id"], string> = {
  version: "settings.backup.restore_dialog.version_unknown",
  accounts: "settings.backup.restore_dialog.none",
  transactions: "settings.backup.restore_dialog.none",
  latest_transaction: "settings.backup.restore_dialog.none",
};

/**
 * BAK-020, BAK-027, #508 (the validated mock) — before a restore: the portfolio in place beside
 * the one that would replace it, what becomes of the first, and the AI agents it disconnects.
 * Stable ids per F25: `restore-dialog`, `restore-cancel`, `restore-confirm`, `restore-agents`.
 */
export function RestoreDialog({ comparison, restoring, onCancel, onConfirm }: RestoreDialogProps) {
  const { t, i18n } = useTranslation();
  const rows = comparisonRows(comparison.in_place, comparison.restored, i18n.language);
  const agents = agentsDisconnectedMessage(comparison.connected_agents, i18n.language);

  // On the body: Settings under it is blurred, which would hold a fixed layer inside it.
  return createPortal(
    <Dialog
      id="restore-dialog"
      isOpen
      onClose={onCancel}
      title={t("settings.backup.restore_dialog.title")}
      maxWidth="max-w-xl"
      disableClose={restoring}
      actions={
        <>
          <Button id="restore-cancel" variant="ghost" onClick={onCancel} disabled={restoring}>
            {t("action.cancel")}
          </Button>
          <Button id="restore-confirm" onClick={onConfirm} disabled={restoring} loading={restoring}>
            {t("settings.backup.restore_dialog.confirm")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="leading-relaxed">{t("settings.backup.restore_dialog.replaces")}</p>
        <table className="w-full rounded-xl bg-m3-surface-container-low text-sm">
          <thead>
            <tr>
              <th
                scope="col"
                className="px-4 py-2"
                aria-label={t("settings.backup.restore_dialog.content")}
              />
              <th scope="col" className="px-4 py-2 text-right font-medium">
                {t("settings.backup.restore_dialog.in_place")}
              </th>
              <th scope="col" className="px-4 py-2 text-right font-medium">
                {t("settings.backup.restore_dialog.backup")}
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map(({ id, inPlace, restored }) => (
              <tr key={id} id={`restore-row-${id}`}>
                <th scope="row" className="px-4 py-2 text-left font-normal">
                  {t(`settings.backup.restore_dialog.row_${id}`)}
                </th>
                <td className="px-4 py-2 text-right text-m3-on-surface">
                  {inPlace ?? t(ABSENT[id])}
                </td>
                <td className="px-4 py-2 text-right text-m3-on-surface">
                  {restored ?? t(ABSENT[id])}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {comparison.puts_aside && (
          <p id="restore-put-aside" className="leading-relaxed">
            {t("settings.backup.restore_dialog.put_aside")}
          </p>
        )}
        {agents && (
          <p
            id="restore-agents"
            className="flex items-start gap-3 rounded-xl bg-m3-tertiary-container px-4 py-3 text-sm text-m3-on-tertiary-container"
          >
            <Unplug size={18} className="mt-0.5 shrink-0" aria-hidden="true" />
            <span>{t(agents.key, agents.vars)}</span>
          </p>
        )}
      </div>
    </Dialog>,
    document.body,
  );
}
