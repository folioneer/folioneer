import type { UpdateError } from "../gateway";

/** Maps an update error to the i18n key of the message the banner shows. */
export function presentUpdateError(error: UpdateError): string {
  switch (error.code) {
    case "AccessRefused":
      return "update.error_access_refused";
    default:
      return "update.error";
  }
}

/** Whether the banner offers to try again: not after a refused access (#873's mock). */
export function isRetryable(error: UpdateError): boolean {
  return error.code !== "AccessRefused";
}
