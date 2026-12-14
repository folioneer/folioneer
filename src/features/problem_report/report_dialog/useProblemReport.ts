import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EmailPlace, ProblemReport, ProblemReportError } from "@/bindings";
import { logger } from "@/lib/logger";
import type { I18nMessage } from "@/ui/format/i18n";
import { problemReportGateway } from "../gateway";
import { type ReportedUpdate, reportedRows } from "../update_failure/presenter";

/** What the last action ended in. */
export type ReportOutcome =
  | "copied"
  | "opened"
  | "copy_failed"
  | "unavailable"
  | ProblemReportError["code"]
  | null;

/**
 * REP — the report of one opening of the dialog: the text, what is added to it as the core
 * prepares it, and its ways out. The core reads the log once: each later request names that
 * moment, so what is copied or sent is what was shown (REP-033). `update` is what happened to an
 * update, when it is about one (REP-015).
 */
export function useProblemReport(update: ReportedUpdate | null = null) {
  const { t } = useTranslation();
  const [text, setTextState] = useState("");
  // REP-022 — masked each time the dialog opens.
  const [masked, setMaskedState] = useState(true);
  const [read, setRead] = useState<{
    report: ProblemReport;
    text: string;
    masked: boolean;
  } | null>(null);
  const [outcome, setOutcome] = useState<ReportOutcome>(null);
  const [sending, setSending] = useState(false);
  const asOf = useRef<string | null>(null);
  const withoutLog = t("problem_report.no_log");

  const updateRows = useMemo(() => {
    const say = (said: I18nMessage | string) =>
      typeof said === "string" ? said : t(said.key, said.vars);
    return (update === null ? [] : reportedRows(update)).map(({ id, label, value }) => ({
      id,
      label: say(label),
      value: say(value),
    }));
  }, [update, t]);

  const request = useCallback(
    () => ({
      text,
      masked,
      as_of: asOf.current,
      without_log: withoutLog,
      update_failure: updateRows.map(({ label, value }) =>
        t("problem_report.update.line", { label, value }),
      ),
    }),
    [text, masked, withoutLog, updateRows, t],
  );

  useEffect(() => {
    let isLatest = true;
    problemReportGateway
      .read(request())
      .then((result) => {
        if (!isLatest) return;
        if (result.status === "error") {
          logger.error("[ProblemReport] reading failed", { code: result.error.code });
          setRead(null);
          setOutcome("unavailable");
          return;
        }
        asOf.current = result.data.as_of;
        setRead({ report: result.data, text, masked });
      })
      .catch((err) => {
        logger.error("[ProblemReport] reading threw", { err });
        if (!isLatest) return;
        setRead(null);
        setOutcome("unavailable");
      });
    return () => {
      isLatest = false;
    };
  }, [request, text, masked]);

  const setText = useCallback((value: string) => {
    setTextState(value);
    setOutcome(null);
  }, []);
  const setMasked = useCallback((value: boolean) => {
    setMaskedState(value);
    setOutcome(null);
  }, []);

  const copy = useCallback(async () => {
    try {
      const result = await problemReportGateway.message(request());
      if (result.status === "error") {
        setOutcome(result.error.code);
        return;
      }
      await navigator.clipboard.writeText(result.data);
      setOutcome("copied");
    } catch (err) {
      logger.error("[ProblemReport] copying threw", { err });
      setOutcome("copy_failed");
    }
  }, [request]);

  const send = useCallback(
    async (place: EmailPlace) => {
      setOutcome(null);
      setSending(true);
      try {
        const result = await problemReportGateway.send(request(), place);
        // REP-034 — the computer may say so when nothing shows: the dialog asks.
        setOutcome(result.status === "error" ? result.error.code : "opened");
      } catch (err) {
        logger.error("[ProblemReport] sending threw", { err });
        setOutcome("NotOpened");
      } finally {
        setSending(false);
      }
    },
    [request],
  );

  return {
    text,
    setText,
    masked,
    setMasked,
    report: read?.report ?? null,
    updateRows,
    outcome,
    // REP-033 — nothing leaves that was not shown: what is on screen is the report of this
    // text, masked as asked.
    canLeave:
      read?.text === text &&
      read.masked === masked &&
      // REP-016 — what happened to an update says enough.
      (text.trim() !== "" || updateRows.length > 0) &&
      !sending,
    copy,
    send,
  };
}
