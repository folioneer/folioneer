import { Download, FolderOpen } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { BackupSummary, KeptCopy, StartFailure } from "@/bindings";
import { ofStart, ReportProblemButton } from "@/features/problem_report";
import { Button } from "@/ui/components/button/Button";
import { Dialog } from "@/ui/components/modal/Dialog";
import { formatIsoDateTimeDayLong } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";
import { BlockedStartLayout, StartText } from "./BlockedStartLayout";
import { heldRows, naming } from "./presenter";
import { type AskedAtStart, useTooRecentStart } from "./useTooRecentStart";
import { VersionInstall } from "./VersionInstall";

/** A start refused because a newer version changed the portfolio. */
type TooRecent = Extract<StartFailure, { kind: "TooRecent" }>;

/** What would take the portfolio's place. */
function Held({ holds, copy }: { holds: BackupSummary; copy: KeptCopy | null }) {
  const { t, i18n } = useTranslation();
  return (
    <dl className="text-sm text-m3-on-surface-variant flex flex-col gap-1">
      {heldRows(holds, copy, i18n.language).map(({ id, label, value }) => (
        <div key={id} id={`blocked-start-${id}`} className="flex justify-between gap-4">
          <dt>{t(label)}</dt>
          <dd className="text-m3-on-surface">
            {value ?? t("settings.backup.restore_dialog.none")}
          </dd>
        </div>
      ))}
    </dl>
  );
}

interface ConfirmProps {
  asked: AskedAtStart;
  version: string | null;
  restoring: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}

function ConfirmRestore({ asked, version, restoring, onCancel, onConfirm }: ConfirmProps) {
  const { t, i18n } = useTranslation();
  const say = ({ key, vars }: I18nMessage) => t(key, vars);
  const { copy, holds } = asked;
  return (
    <Dialog
      id="blocked-start-confirm"
      isOpen
      onClose={onCancel}
      title={
        copy === null
          ? t("settings.backup.restore_dialog.title")
          : t("blocked_start.confirm_title", {
              date: formatIsoDateTimeDayLong(copy.made_at, i18n.language),
            })
      }
      maxWidth="max-w-lg"
      disableClose={restoring}
      actions={
        <>
          <Button id="blocked-start-cancel" variant="ghost" onClick={onCancel} disabled={restoring}>
            {t("action.cancel")}
          </Button>
          <Button
            id="blocked-start-restore"
            onClick={onConfirm}
            disabled={restoring}
            loading={restoring}
          >
            {t("settings.backup.restore_dialog.confirm")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 leading-relaxed">
        {copy === null && (
          <div className="rounded-2xl bg-m3-surface-container p-4">
            <Held holds={holds} copy={null} />
          </div>
        )}
        <p>
          {copy === null
            ? t("blocked_start.confirm_file")
            : say(naming("blocked_start.confirm_copy", copy.app_version))}
        </p>
        <p>{say(naming("blocked_start.confirm_put_aside", version))}</p>
        {version !== null && <p>{t("blocked_start.confirm_not_offered", { version })}</p>}
      </div>
    </Dialog>
  );
}

/**
 * UPD-040, UPD-041, BAK-029, #1125 (the validated mock) — a newer version changed the portfolio:
 * the copy offered or a backup file takes its place once confirmed, or that version is installed
 * again (UPD-042). Stable ids per F25: `blocked-start-restore-copy`, `blocked-start-install`,
 * `blocked-start-restore-file`, `blocked-start-cancel`, `blocked-start-restore`,
 * `blocked-start-error`.
 */
export function TooRecentStart({ failure }: { failure: TooRecent }) {
  const { running, version } = failure;
  const { t } = useTranslation();
  const say = ({ key, vars }: I18nMessage) => t(key, vars);
  const start = useTooRecentStart();
  const { offered, asked, work, error } = start;
  const [installing, setInstalling] = useState(false);

  if (installing) return <VersionInstall failure={failure} />;

  let found = "";
  if (offered === null) found = t("blocked_start.not_changed");
  else if (offered)
    found =
      offered.copy.app_version === running
        ? t("blocked_start.own_copy")
        : t("blocked_start.other_copy");

  return (
    <BlockedStartLayout title={t("blocked_start.too_recent_title")}>
      <StartText id="blocked-start-message">
        {say(naming("blocked_start.too_recent", version, { running }))} {found}
      </StartText>
      {offered && (
        <>
          <section
            id="blocked-start-copy"
            aria-labelledby="blocked-start-copy-title"
            className="rounded-2xl bg-m3-surface-container p-4 flex flex-col gap-3"
          >
            <h2 id="blocked-start-copy-title" className="text-sm font-medium text-m3-on-surface">
              {say(naming("blocked_start.copy_title", offered.copy.app_version))}
            </h2>
            <Held holds={offered.holds} copy={offered.copy} />
          </section>
          <StartText>{say(naming("blocked_start.lost", version))}</StartText>
        </>
      )}
      {offered === null && (
        <StartText id="blocked-start-no-copy">
          {say(naming("blocked_start.no_copy", version, { running }))}
        </StartText>
      )}
      {error && (
        <p id="blocked-start-error" role="alert" className="text-sm text-m3-error">
          {say(error)}
        </p>
      )}
      <div className="flex flex-wrap gap-3">
        {offered && (
          <Button id="blocked-start-restore-copy" onClick={start.askCopy} disabled={work !== null}>
            {t("blocked_start.action_restore_copy")}
          </Button>
        )}
        {offered !== undefined && version !== null && (
          <Button
            id="blocked-start-install"
            variant={offered ? "outline" : "primary"}
            icon={<Download size={16} />}
            onClick={() => setInstalling(true)}
            disabled={work !== null}
          >
            {t("blocked_start.action_install", { version })}
          </Button>
        )}
        {offered !== undefined && (
          <Button
            id="blocked-start-restore-file"
            variant={offered ? "ghost" : "outline"}
            icon={<FolderOpen size={16} />}
            onClick={() => void start.askFile()}
            disabled={work !== null}
            loading={work === "reading"}
          >
            {t("settings.backup.action_restore_file")}
          </Button>
        )}
        <ReportProblemButton
          id="blocked-start-report"
          update={ofStart(failure)}
          disabled={work !== null}
        />
      </div>
      {asked && (
        <ConfirmRestore
          asked={asked}
          version={version}
          restoring={work === "restoring"}
          onCancel={start.cancel}
          onConfirm={() => void start.confirm()}
        />
      )}
    </BlockedStartLayout>
  );
}
