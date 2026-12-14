import { useCallback, useEffect, useState } from "react";
import type { RestoredAtStart } from "@/bindings";
import { logger } from "@/lib/logger";
import { forgetRestoredAtStart, getRestoredAtStart } from "../gateway";

/** UPD-047 — the restore made before the portfolio was open: forgotten as soon as it is told. */
export function useRestoredBanner() {
  const [restored, setRestored] = useState<RestoredAtStart | null>(null);

  useEffect(() => {
    let cancelled = false;
    getRestoredAtStart()
      .then((kept) => {
        if (!cancelled) setRestored(kept);
      })
      .catch((error) => logger.error("[RestoredBanner] unreadable", { error }));
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (restored === null) return;
    forgetRestoredAtStart().catch((error) =>
      logger.error("[RestoredBanner] not forgotten", { error }),
    );
  }, [restored]);

  const dismiss = useCallback(() => setRestored(null), []);
  return { restored, dismiss };
}
