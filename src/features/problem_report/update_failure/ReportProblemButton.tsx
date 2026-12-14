import { MessageSquareWarning } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components";
import { ProblemReportDialog } from "../report_dialog/ProblemReportDialog";
import type { ReportedUpdate } from "./presenter";

interface ReportProblemButtonProps {
  id: string;
  /** What the report tells by itself. */
  update: ReportedUpdate;
  variant?: "primary" | "ghost";
  /** In a banner: smaller, without an icon. */
  inBanner?: boolean;
  disabled?: boolean;
}

/**
 * REP-015, REP-017, #1125 (the validated mock) — opens the report of what happened to an update.
 * It holds its own dialog: a blocked start has no page to open one from.
 */
export function ReportProblemButton({
  id,
  update,
  variant = "ghost",
  inBanner = false,
  disabled,
}: ReportProblemButtonProps) {
  const { t } = useTranslation();
  // REP-033 — as it was when opened: what is shown is what leaves, whatever happens meanwhile.
  const [reported, setReported] = useState<ReportedUpdate | null>(null);
  return (
    <>
      <Button
        id={id}
        variant={variant}
        size={inBanner ? "sm" : undefined}
        icon={inBanner ? undefined : <MessageSquareWarning size={16} />}
        onClick={() => setReported(update)}
        disabled={disabled}
      >
        {update.failure === null && !inBanner
          ? t("problem_report.action")
          : t("problem_report.action_this")}
      </Button>
      {reported && <ProblemReportDialog update={reported} onClose={() => setReported(null)} />}
    </>
  );
}
