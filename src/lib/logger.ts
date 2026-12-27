import { invoke } from "@tauri-apps/api/core";

type LogLevel = "trace" | "debug" | "info" | "warn" | "error";

/** An `Error` writes itself as `{}`: its kind and its sentence are told instead (REP-021). */
function withErrors(_key: string, value: unknown): unknown {
  return value instanceof Error ? { error: value.name, message: value.message } : value;
}

function formatValues(values: unknown[]): string | null {
  if (values.length === 0) return null;
  try {
    return JSON.stringify(values, withErrors);
  } catch {
    return JSON.stringify("[Circular or Non-Serializable Object]");
  }
}

function createLogger(level: LogLevel) {
  /**
   * `message` is fixed text, with nothing filled in: a problem report shows it as it is, and
   * masks `values` (REP-020).
   */
  return (message: string, ...values: unknown[]): void => {
    // console.trace prints a stack trace — use console.log for plain trace output
    const consoleMethod = level === "trace" ? "log" : level;
    // biome-ignore lint/suspicious/noConsole: the logger's own call, the only one of the frontend
    console[consoleMethod](message, ...values);
    invoke("log_frontend", { level, message, values: formatValues(values) }).catch(() => {});
  };
}

export const logger = {
  trace: createLogger("trace"),
  debug: createLogger("debug"),
  info: createLogger("info"),
  warn: createLogger("warn"),
  error: createLogger("error"),
};
