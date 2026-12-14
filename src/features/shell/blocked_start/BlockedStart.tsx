import { ChevronDown, ChevronRight } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { StartFailure } from "@/bindings";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { BlockedStartLayout, StartText } from "./BlockedStartLayout";
import { TooRecentStart } from "./TooRecentStart";

/** The error as the log has it, closed at first. */
function TechnicalDetails({ detail }: { detail: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <div className="flex flex-col gap-2">
      <Button
        id="blocked-start-details"
        variant="ghost"
        size="sm"
        icon={<Chevron size={16} />}
        aria-expanded={open}
        aria-controls="blocked-start-detail"
        onClick={() => setOpen(!open)}
        className="self-start -ml-3"
      >
        {t("blocked_start.details")}
      </Button>
      <p
        id="blocked-start-detail"
        hidden={!open}
        className="font-mono text-xs break-all text-m3-on-surface-variant pl-5"
      >
        {detail}
      </p>
    </div>
  );
}

/** UPD-034, UPD-048 — a portfolio put back after a failed migration, or that cannot be opened. */
function NotOpened({ detail, backupsDir }: { detail: string; backupsDir: string | null }) {
  const { t } = useTranslation();
  return (
    <BlockedStartLayout title={t("blocked_start.not_opened_title")}>
      <StartText id="blocked-start-message">
        {backupsDir === null ? t("blocked_start.not_opened") : t("app.migration_restored")}
      </StartText>
      {backupsDir !== null && (
        <div className="flex flex-col gap-1">
          <StartText>{t("app.migration_backups")}</StartText>
          <p id="blocked-start-backups" className="font-mono text-xs break-all text-m3-on-surface">
            {backupsDir}
          </p>
        </div>
      )}
      <TechnicalDetails detail={detail} />
    </BlockedStartLayout>
  );
}

/** UPD-018, #1125 (the validated mock) — the application blocked: the portfolio is not open. */
export function BlockedStart({ failure }: { failure: StartFailure }) {
  useEffect(() => {
    logger.info("[BlockedStart] mounted", { kind: failure.kind });
  }, [failure.kind]);

  switch (failure.kind) {
    case "TooRecent":
      return <TooRecentStart running={failure.running} version={failure.version} />;
    case "PutBack":
      return <NotOpened detail={failure.detail} backupsDir={failure.backups_dir} />;
    case "NotOpened":
      return <NotOpened detail={failure.detail} backupsDir={null} />;
    default: {
      const _exhaustive: never = failure;
      return _exhaustive;
    }
  }
}
