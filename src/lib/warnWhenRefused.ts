import type { Result } from "@/bindings";
import { logger } from "./logger";

/**
 * MKT-062, SPL-040 — a write nobody waits for, beside one already recorded: refused or failed, it
 * leaves `message` as a warning in the log and shows nothing.
 */
export function warnWhenRefused(write: Promise<Result<unknown, unknown>>, message: string): void {
  write
    .then((result) => {
      if (result.status === "error") logger.warn(message, { error: result.error });
    })
    .catch((error) => logger.warn(message, { error }));
}
