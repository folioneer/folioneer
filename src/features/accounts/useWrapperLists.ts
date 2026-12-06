import { useEffect, useState } from "react";
import type { WrapperLists } from "@/bindings";
import { logger } from "@/lib/logger";
import { accountGateway } from "./gateway";

// ACC-041B — the lists follow the portfolio's country: read at each opening, the request
// itself shared, so views mounted together ask once.
let reading: Promise<WrapperLists | null> | null = null;

function readShared(): Promise<WrapperLists | null> {
  reading ??= accountGateway
    .getWrapperLists()
    .then((result) => {
      if (result.status === "ok") return result.data;
      // The fields stay hidden; a later view asks again.
      logger.error("[useWrapperLists] reading the wrapper lists failed", {
        code: result.error.code,
      });
      return null;
    })
    .catch((error) => {
      logger.error("[useWrapperLists] reading the wrapper lists failed", { error });
      return null;
    })
    .finally(() => {
      reading = null;
    });
  return reading;
}

/** ACC-045 — the wrapper lists, or null until they are read (or when they cannot be). */
export function useWrapperLists(): WrapperLists | null {
  const [lists, setLists] = useState<WrapperLists | null>(null);
  useEffect(() => {
    let mounted = true;
    readShared().then((read) => {
      if (mounted && read) setLists(read);
    });
    return () => {
      mounted = false;
    };
  }, []);
  return lists;
}
