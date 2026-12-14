import type {
  FailedUpdate,
  RestoredAtStart,
  StartFailure,
  UpdateError,
  UpdateStep,
  VersionInstallError,
} from "@/bindings";
import type { I18nMessage } from "@/ui/format/i18n";

/** REP-018 — what happened to an update, or to a way back; a version is null when not known. */
export interface ReportedUpdate {
  /** The version in use before. */
  from: string | null;
  /** The one it was going to. */
  to: string | null;
  /** The step that failed and the kind of its error; null when the user went back. */
  failure: { step: UpdateStep | "Download" | "Installation"; error: string } | null;
  /** Null when migrations may have changed it before it failed to open. */
  portfolio: "put_back" | "not_put_back" | "restored" | "untouched" | null;
  /** The return, or the installation asked for since, that was refused as well. */
  since: { version: string | null; error: VersionInstallError["code"] } | null;
}

/** The version before is known of an opening only once the migrations ran. */
function portfolioOf({
  step,
  version,
  running,
}: Extract<StartFailure, { kind: "NotOpened" }>): ReportedUpdate["portfolio"] {
  if (step === "Migration") return "not_put_back";
  return step === "Opening" && version !== null && version !== running ? null : "untouched";
}

/** UPD-018 — what stopped a start, and the installation refused since. */
export function ofStart(
  failure: StartFailure,
  refused: VersionInstallError["code"] | null = null,
): ReportedUpdate {
  const since = refused === null ? null : { version: failure.version, error: refused };
  switch (failure.kind) {
    case "TooRecent":
      return {
        from: failure.version,
        to: failure.running,
        failure: null,
        portfolio: "untouched",
        since,
      };
    case "PutBack":
      return {
        from: failure.version,
        to: failure.running,
        failure: { step: "Migration", error: failure.error },
        portfolio: "put_back",
        since,
      };
    case "NotOpened":
      return {
        from: failure.version,
        to: failure.running,
        failure: { step: failure.step, error: failure.error },
        portfolio: portfolioOf(failure),
        since,
      };
    default: {
      const _exhaustive: never = failure;
      return _exhaustive;
    }
  }
}

/** UPD-047 — an update that failed, told by the version used before. */
export function ofFailedUpdate(failed: FailedUpdate): ReportedUpdate {
  return {
    from: failed.from,
    to: failed.version,
    failure: { step: failed.step, error: failed.error },
    portfolio: failed.put_back ? "put_back" : "not_put_back",
    since: null,
  };
}

/** BAK-029 — the user went back, and restored the portfolio. */
export function ofRestore(restored: RestoredAtStart): ReportedUpdate {
  return {
    from: restored.version_left,
    to: restored.version_reached,
    failure: null,
    portfolio: "restored",
    since: null,
  };
}

/** UPD-023 — a download or an installation that failed while the portfolio was open. */
export function ofUpdate(
  running: string | null,
  version: string | null,
  step: "Download" | "Installation",
  error: UpdateError["code"] | "NoAnswer",
): ReportedUpdate {
  return {
    from: running,
    to: version,
    failure: { step, error },
    portfolio: "untouched",
    since: null,
  };
}

/** One fact of it; a `value` as it is written is a string, one to translate a message. */
export interface ReportedRow {
  id: "versions" | "step" | "error" | "portfolio" | "since";
  label: I18nMessage;
  value: I18nMessage | string;
}

const text = (key: string, vars?: Record<string, string>): I18nMessage => ({
  key: `problem_report.update.${key}`,
  vars,
});

/** The versions; a single one, when no other is known or the portfolio was already its own. */
function versionsRow({ from, to, failure }: ReportedUpdate): ReportedRow | null {
  const id = "versions";
  const label = text(failure === null ? "went_back" : "update");
  if (from !== null && to !== null && from !== to)
    return { id, label, value: text("from_to", { from, to }) };
  if (failure === null && to !== null) return { id, label, value: text("to", { to }) };
  const only = to ?? from;
  return only === null ? null : { id, label: text("version"), value: only };
}

/** REP-018, #1125 (the validated mock) — what happened, a fact a row. */
export function reportedRows(update: ReportedUpdate): ReportedRow[] {
  const rows: ReportedRow[] = [];
  const versions = versionsRow(update);
  if (versions !== null) rows.push(versions);
  if (update.failure !== null) {
    rows.push({
      id: "step",
      label: text("failed_step"),
      value: text(`step.${update.failure.step}`),
    });
    rows.push({ id: "error", label: text("error"), value: update.failure.error });
  }
  if (update.portfolio !== null) {
    const putBack = update.portfolio === "put_back" || update.portfolio === "not_put_back";
    rows.push({
      id: "portfolio",
      label: text(putBack ? "put_back" : "portfolio"),
      value: text(`portfolio_is.${update.portfolio}`),
    });
  }
  if (update.since !== null) {
    const { version, error } = update.since;
    rows.push({
      id: "since",
      label: version === null ? text("since_unknown") : text("since", { version }),
      value: text("refused", { error }),
    });
  }
  return rows;
}
