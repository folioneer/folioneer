import { ChevronDown, ChevronRight } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { StartFailure } from "@/bindings";
import { ofStart, ReportProblemButton } from "@/features/problem_report";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { BlockedStartLayout, StartText } from "./BlockedStartLayout";
import { TooRecentStart } from "./TooRecentStart";
import { VersionInstall } from "./VersionInstall";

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

/** UPD-048 — a portfolio that cannot be opened. */
function NotOpened({ failure }: { failure: Extract<StartFailure, { kind: "NotOpened" }> }) {
  const { t } = useTranslation();
  return (
    <BlockedStartLayout title={t("blocked_start.not_opened_title")}>
      <StartText id="blocked-start-message">{t("blocked_start.not_opened")}</StartText>
      <TechnicalDetails detail={failure.detail} />
      <div>
        <ReportProblemButton
          id="blocked-start-report"
          variant="primary"
          update={ofStart(failure)}
        />
      </div>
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
      return <TooRecentStart failure={failure} />;
    case "PutBack":
      return <VersionInstall failure={failure} />;
    case "NotOpened":
      return <NotOpened failure={failure} />;
    default: {
      const _exhaustive: never = failure;
      return _exhaustive;
    }
  }
}
