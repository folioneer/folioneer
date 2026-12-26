import type { Result } from "@/bindings";

/**
 * MKT-062, SPL-040 — a write nobody waits for, beside one already recorded: refused or failed, it
 * is told to `warn`, which leaves it in the log, and nothing is shown.
 */
export function whenRefused(
  write: Promise<Result<unknown, unknown>>,
  warn: (error: unknown) => void,
): void {
  write
    .then((result) => {
      if (result.status === "error") warn(result.error);
    })
    .catch(warn);
}
