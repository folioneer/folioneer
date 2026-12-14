import { Check, Copy } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components";
import { CheckboxField, TextareaField } from "@/ui/components/field";
import { Dialog } from "@/ui/components/modal/Dialog";
import { GuideLink } from "../guide_link/GuideLink";
import type { ReportedUpdate } from "../update_failure/presenter";
import { useProblemReport } from "./useProblemReport";

/** REP-012 — the longest text the core takes. */
const LONGEST_TEXT = 1_000;

interface ProblemReportDialogProps {
  /** REP-015 — what happened to an update, when the report is about one. */
  update?: ReportedUpdate;
  onClose: () => void;
}

/**
 * REP, #1031 (the validated mock) — a problem or an opinion, with all that is added to it
 * shown, opened where the user reads their email (REP-036) or copied. Mounted while it is open: each opening
 * starts a new report, masked (REP-022).
 */
export function ProblemReportDialog({ update, onClose }: ProblemReportDialogProps) {
  const { t } = useTranslation();
  const { text, setText, masked, setMasked, report, updateRows, outcome, canLeave, copy, send } =
    useProblemReport(update);
  const worked = update?.failure ? update.from : null;
  const failure = outcome === null || outcome === "copied" || outcome === "opened" ? null : outcome;

  useEffect(() => {
    logger.info("[ProblemReportDialog] mounted");
  }, []);

  return (
    <Dialog
      id="problem-report-dialog"
      isOpen
      onClose={onClose}
      maxWidth="max-w-xl"
      title={t("problem_report.title")}
      actions={
        <div className="flex w-full flex-col gap-3">
          <p id="problem-report-places" className="text-sm font-medium text-m3-on-surface">
            {t("problem_report.send_with")}
          </p>
          <div className="flex w-full flex-wrap items-center gap-2">
            <fieldset aria-labelledby="problem-report-places" className="contents">
              <Button
                id="problem-report-gmail"
                disabled={!canLeave}
                onClick={() => void send("Gmail")}
              >
                {t("problem_report.gmail")}
              </Button>
              <Button
                id="problem-report-outlook"
                disabled={!canLeave}
                onClick={() => void send("OutlookCom")}
              >
                {t("problem_report.outlook")}
              </Button>
              <Button
                id="problem-report-proton"
                disabled={!canLeave}
                onClick={() => void send("ProtonMail")}
              >
                {t("problem_report.proton")}
              </Button>
              <Button
                id="problem-report-email-program"
                disabled={!canLeave}
                onClick={() => void send("EmailProgram")}
              >
                {t("problem_report.email_program")}
              </Button>
            </fieldset>
            <Button
              id="problem-report-copy"
              variant="outline"
              disabled={!canLeave}
              icon={
                outcome === "copied" ? <Check className="w-4 h-4" /> : <Copy className="w-4 h-4" />
              }
              onClick={() => void copy()}
            >
              {outcome === "copied" ? t("problem_report.copied") : t("problem_report.copy")}
            </Button>
          </div>
        </div>
      }
    >
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center gap-2">
          <p className="text-sm">{t("guide.question")}</p>
          <GuideLink id="problem-report-guide" size="sm" />
        </div>
        <TextareaField
          id="problem-report-text"
          label={update ? t("problem_report.text_optional") : t("problem_report.text")}
          placeholder={
            worked !== null
              ? t("problem_report.placeholder_update", { version: worked })
              : t("problem_report.placeholder")
          }
          rows={4}
          maxLength={LONGEST_TEXT}
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
        {report && (
          <div className="flex flex-col gap-2 rounded-2xl bg-m3-surface-container p-4">
            <p className="text-sm font-medium text-m3-on-surface">{t("problem_report.added")}</p>
            <p id="problem-report-build" className="text-sm">
              {report.build} · {report.system}
            </p>
            {updateRows.length > 0 && (
              <dl id="problem-report-update" className="flex flex-col gap-1 text-sm">
                {updateRows.map(({ id, label, value }) => (
                  <div
                    key={id}
                    id={`problem-report-update-${id}`}
                    className="flex justify-between gap-4"
                  >
                    <dt>{label}</dt>
                    <dd className="text-right text-m3-on-surface">{value}</dd>
                  </div>
                ))}
              </dl>
            )}
            {report.has_log ? (
              <>
                {report.log_lines.length > 0 && (
                  <pre
                    id="problem-report-log"
                    className="rounded-xl bg-m3-surface-container-highest p-3 font-mono text-xs text-m3-on-surface"
                  >
                    {/* All that is sent shows: a long line goes on under its text. */}
                    {report.log_lines.map((line, index) => (
                      <span
                        // biome-ignore lint/suspicious/noArrayIndexKey: two lines may be alike, and none moves
                        key={index}
                        className="block whitespace-pre-wrap break-words pl-[16ch] -indent-[16ch]"
                      >
                        {line}
                      </span>
                    ))}
                  </pre>
                )}
                <CheckboxField
                  id="problem-report-mask"
                  label={t("problem_report.mask")}
                  description={masked ? t("problem_report.masked") : t("problem_report.shown")}
                  checked={masked}
                  onChange={setMasked}
                />
              </>
            ) : (
              <p id="problem-report-no-log" className="text-sm">
                {t("problem_report.no_log")}
              </p>
            )}
          </div>
        )}
        {failure && (
          <p id="problem-report-error" className="text-sm text-m3-error" role="alert">
            {t(`problem_report.error.${failure}`, { limit: LONGEST_TEXT })}
          </p>
        )}
        <p
          id="problem-report-hint"
          role="status"
          className={outcome === "opened" ? "text-sm text-m3-on-surface" : "text-xs"}
        >
          {outcome === "opened" ? t("problem_report.opened") : t("problem_report.you_send")}
        </p>
        {report && (
          <p className="text-sm">
            {t("problem_report.recipient")}{" "}
            <span
              id="problem-report-recipient"
              className="select-all font-medium text-m3-on-surface"
            >
              {report.recipient}
            </span>
          </p>
        )}
      </div>
    </Dialog>
  );
}
