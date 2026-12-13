import type {
  CurrencyError,
  DataExportError,
  ExportReport,
  PriceProviderChoiceError,
  RateHistoryBackfillError,
  ScheduledFetchError,
  ScheduledFetchRun,
} from "@/bindings";
import type { I18nMessage } from "@/ui/format/i18n";

/** F27 — Maps a refused price source (MKT-214) to an i18n key. */
export function priceProviderChoiceErrorToI18n(error: PriceProviderChoiceError): I18nMessage {
  switch (error.code) {
    case "NotOffered":
    case "NotSaved":
      return { key: `error.price_provider.${error.code}` };
    default: {
      const _exhaustive: never = error;
      return _exhaustive;
    }
  }
}

/**
 * F27 — Maps a `ScheduledFetchError` to an i18n key. Pure: no React, no
 * `useTranslation`. The exhaustive switch on `code` lets TypeScript catch any
 * new variant at compile time. Keys live under the `error.scheduled_fetch.*`
 * namespace so they don't collide with the shared `error.*` codes used by
 * other bounded contexts.
 */
export function scheduledFetchErrorToI18n(error: ScheduledFetchError): I18nMessage {
  switch (error.code) {
    case "InvalidTriggerTime":
    case "ScheduleRegistrationFailed":
    case "ScheduleRemovalFailed":
    case "DatabaseError":
      return { key: `error.scheduled_fetch.${error.code}` };
    case "NoExternalProvider":
      return { key: "error.NoExternalProvider" };
    default: {
      const _exhaustive: never = error;
      return _exhaustive;
    }
  }
}

/**
 * SPF-052 — Formats the Settings section's status line from the most recent
 * run: when it ran, its outcome, and its counts. `null` (fresh install, no
 * run has ever executed) maps to a distinct "no download yet" key.
 */
export function formatScheduledFetchStatusLine(lastRun: ScheduledFetchRun | null): I18nMessage {
  if (lastRun === null) {
    return { key: "settings.scheduled_fetch.status_none" };
  }
  switch (lastRun.outcome) {
    case "Succeeded":
      return {
        key: "settings.scheduled_fetch.status_succeeded",
        vars: {
          executedAt: lastRun.executed_at,
          updatedCount: lastRun.updated_count,
          skippedCount: lastRun.skipped_count,
        },
      };
    case "Failed":
      return {
        key: "settings.scheduled_fetch.status_failed",
        vars: { executedAt: lastRun.executed_at },
      };
    case "SkippedAlreadyRun":
      return {
        key: "settings.scheduled_fetch.status_skipped",
        vars: { executedAt: lastRun.executed_at },
      };
    default: {
      const _exhaustive: never = lastRun.outcome;
      return _exhaustive;
    }
  }
}

/** F27 — a failed read or choice of the reference currency, under `error.currency.*`. */
export function referenceCurrencyErrorToI18n(error: CurrencyError): I18nMessage {
  switch (error.code) {
    case "InvalidDateFormat":
      return { key: "error.currency.InvalidDateFormat", vars: { date: error.date } };
    case "NotPositive":
    case "RateOutOfRange":
    case "NonFinite":
    case "DateInFuture":
    case "InvalidCurrency":
    case "InvalidCountry":
    case "IdentityPair":
    case "RateNotFound":
    case "ProviderUnreachable":
    case "DatabaseError":
      return { key: `error.currency.${error.code}` };
    default: {
      const _exhaustive: never = error;
      return _exhaustive;
    }
  }
}

/** F27 — a failed fetch of the rate histories after a choice (FXR-114). */
export function rateHistoryErrorToI18n(error: RateHistoryBackfillError): I18nMessage {
  switch (error.code) {
    case "ProviderUnreachable":
    case "DatabaseError":
      return { key: `error.currency.${error.code}` };
    default: {
      const _exhaustive: never = error;
      return _exhaustive;
    }
  }
}

/** #509 (the validated mock) — the last part of a path, whatever its separator. */
export function lastPart(path: string): string {
  return (
    path
      .replace(/[\\/]+$/, "")
      .split(/[\\/]/)
      .pop() ?? path
  );
}

/** EXP-016 — where the export went and what it holds. */
export function exportDoneMessage(report: ExportReport): I18nMessage {
  return {
    key: "settings.your_data.done",
    vars: {
      name: lastPart(report.written_to),
      accounts: report.accounts,
      assets: report.assets,
      transactions: report.transactions,
      prices: report.prices,
    },
  };
}

/** F27 / EXP-016 — a failed export: nothing written, and why. */
export function exportErrorToI18n(error: DataExportError): I18nMessage {
  switch (error.code) {
    case "FolderUnavailable":
      return { key: "settings.your_data.failed.folder_unavailable" };
    case "WriteFailed":
      return { key: "settings.your_data.failed.write_failed" };
    case "DatabaseError":
      return { key: "settings.your_data.failed.database_error" };
    default: {
      const _exhaustive: never = error;
      return _exhaustive;
    }
  }
}
