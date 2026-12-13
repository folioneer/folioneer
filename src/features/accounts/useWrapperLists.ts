import { useEffect, useRef, useState } from "react";
import type { WrapperLists } from "@/bindings";
import { logger } from "@/lib/logger";
import { accountGateway } from "./gateway";

async function read(): Promise<WrapperLists | null> {
  try {
    const result = await accountGateway.getWrapperLists();
    if (result.status === "ok") return result.data;
    // The fields stay hidden; a later view asks again.
    logger.error("[useWrapperLists] reading the wrapper lists failed", {
      code: result.error.code,
    });
  } catch (error) {
    logger.error("[useWrapperLists] reading the wrapper lists failed", { error });
  }
  return null;
}

// The request of an opening is shared, so views mounted together ask once.
let opening: Promise<WrapperLists | null> | null = null;

function readAtOpening(): Promise<WrapperLists | null> {
  opening ??= read().finally(() => {
    opening = null;
  });
  return opening;
}

/**
 * ACC-045 — the wrapper lists, or null until they are read (or when they cannot be).
 * ACC-041B — they follow the portfolio's country: read at each opening, and again when it
 * changes while the view stays mounted.
 */
export function useWrapperLists(): WrapperLists | null {
  const [lists, setLists] = useState<WrapperLists | null>(null);
  // F29 — only the answer to the latest request is kept; none once unmounted.
  const latestRequest = useRef(0);

  useEffect(() => {
    const keep = async (reading: Promise<WrapperLists | null>) => {
      const request = ++latestRequest.current;
      const answer = await reading;
      if (request === latestRequest.current) setLists(answer);
    };

    keep(readAtOpening());
    const unlisten = accountGateway.subscribeToEvents((type) => {
      // Never the opening's request: it may have been answered for the country before.
      if (type === "PortfolioCountryUpdated") keep(read());
    });
    return () => {
      latestRequest.current++;
      unlisten.then((stop) => stop());
    };
  }, []);
  return lists;
}
