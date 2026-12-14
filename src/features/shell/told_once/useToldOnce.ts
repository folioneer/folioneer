import { useCallback, useEffect, useState } from "react";
import { logger } from "@/lib/logger";

/** UPD-047 — what the core keeps until it is told: read, then forgotten as soon as it is. */
export function useToldOnce<Told>(
  name: string,
  read: () => Promise<Told | null>,
  forget: () => Promise<void>,
) {
  const [told, setTold] = useState<Told | null>(null);

  useEffect(() => {
    logger.info("[ToldOnce] mounted", { name });
    let cancelled = false;
    read()
      .then((kept) => {
        if (!cancelled) setTold(kept);
      })
      .catch((error) => logger.error("[ToldOnce] unreadable", { name, error }));
    return () => {
      cancelled = true;
    };
  }, [name, read]);

  useEffect(() => {
    if (told === null) return;
    forget().catch((error) => logger.error("[ToldOnce] not forgotten", { name, error }));
  }, [name, told, forget]);

  const dismiss = useCallback(() => setTold(null), []);
  return { told, dismiss };
}
