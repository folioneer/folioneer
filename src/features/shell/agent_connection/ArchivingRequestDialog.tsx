import { useTranslation } from "react-i18next";
import type { ArchivingRequest } from "@/bindings";
import { Button } from "@/ui/components/button/Button";
import { Dialog } from "@/ui/components/modal/Dialog";
import { formatIsoDateNumeric } from "@/ui/format/date";
import { useActiveAfterAMoment } from "./useActiveAfterAMoment";
import { useKeepFocusOnActions } from "./useKeepFocusOnActions";

interface ArchivingRequestDialogProps {
  request: ArchivingRequest;
  onAnswer: (requestId: number, accept: boolean) => void;
}

const DIALOG_ID = "agent-archiving-dialog";

/**
 * AGT-111 — an agent asks to archive or to unarchive an account. The dialog shows the
 * account's name, its bank and the date of its latest transaction, each of the last two when
 * it has one, and what would become of it. Refusing is the filled action in focus; the other
 * is inactive for a moment after the dialog appears; the keyboard's focus stays on the two
 * actions, and the dialog closes only by an answer.
 */
export function ArchivingRequestDialog({ request, onAnswer }: ArchivingRequestDialogProps) {
  const { t, i18n } = useTranslation();
  const canAccept = useActiveAfterAMoment();

  useKeepFocusOnActions(DIALOG_ID);

  const { name, bank, latest_transaction: latest } = request.account;
  const rows: [key: string, label: string, value: string][] = [
    ["account", t("agent.archiving_account"), name],
  ];
  if (bank) rows.push(["bank", t("agent.archiving_bank"), bank]);
  if (latest) {
    rows.push([
      "latest",
      t("agent.archiving_latest_transaction"),
      formatIsoDateNumeric(latest, i18n.language),
    ]);
  }

  const actions = (
    <>
      <Button
        id="agent-archiving-accept"
        variant="outline"
        disabled={!canAccept}
        onClick={() => onAnswer(request.id, true)}
      >
        {request.archive ? t("agent.archiving_archive") : t("agent.archiving_unarchive")}
      </Button>
      <Button
        id="agent-archiving-refuse"
        variant="primary"
        autoFocus
        onClick={() => onAnswer(request.id, false)}
      >
        {t("agent.archiving_refuse")}
      </Button>
    </>
  );

  return (
    <Dialog
      id={DIALOG_ID}
      isOpen
      onClose={() => onAnswer(request.id, false)}
      title={
        request.archive
          ? t("agent.archiving_title_archive", { client: request.client })
          : t("agent.archiving_title_unarchive", { client: request.client })
      }
      actions={actions}
      maxWidth="max-w-xl"
      disableClose
    >
      <div className="flex flex-col gap-4 text-sm text-m3-on-surface">
        <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 rounded-2xl bg-m3-surface-variant/60 px-4 py-3">
          {rows.map(([key, label, value]) => (
            <div key={key} className="contents">
              <dt className="text-m3-on-surface-variant">{label}</dt>
              <dd className="font-medium break-words">{value}</dd>
            </div>
          ))}
        </dl>
        <div>
          <p className="font-medium">{t("agent.archiving_becomes")}</p>
          <p className="text-m3-on-surface-variant">
            {request.archive
              ? t("agent.archiving_becomes_archived")
              : t("agent.archiving_becomes_unarchived")}
          </p>
        </div>
        <p className="text-m3-on-surface-variant">{t("agent.archiving_covers")}</p>
      </div>
    </Dialog>
  );
}
