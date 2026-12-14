import { useCallback, useState } from "react";
import { logger } from "@/lib/logger";
import { problemReportGateway } from "../gateway";

/** #1032 — opens the guide in the window's language: French, or else English. */
export function useGuideLink() {
  const [refused, setRefused] = useState(false);

  const openGuide = useCallback(async (language: string) => {
    setRefused(false);
    try {
      const result = await problemReportGateway.openGuide(language.startsWith("fr"));
      setRefused(result.status === "error");
    } catch (error) {
      logger.error("[GuideLink] opening the guide threw", { error });
      setRefused(true);
    }
  }, []);

  return { refused, openGuide };
}
