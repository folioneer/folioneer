import { useNavigate } from "@tanstack/react-router";
import { useCallback, useState } from "react";
import type { DemoError } from "@/bindings";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";
import { openDemo } from "../gateway";
import { presentDemoError } from "./presenter";

/**
 * DEM-010, DEM-011 — Settings' "Explore the demo": offered when a demo exists for the
 * portfolio's country and it is not open; once open, the window shows the accounts page of the
 * demo and Settings closes (`onOpened`). The store re-reads the portfolio on `DemoOpened`.
 */
export function useDemoSection(onOpened: () => void) {
  const demo = useAppStore((state) => state.demo);
  const navigate = useNavigate();
  const [opening, setOpening] = useState(false);
  const [error, setError] = useState<DemoError | null>(null);

  const explore = useCallback(async () => {
    setOpening(true);
    setError(null);
    const result = await openDemo();
    if (result.status === "error") {
      logger.error("[DemoSection] opening the demo failed", { code: result.error.code });
      setError(result.error);
      setOpening(false);
      return;
    }
    // Settings closes, and this section with it: `opening` is not reset.
    onOpened();
    await navigate({ to: "/accounts" });
  }, [navigate, onOpened]);

  return {
    available: demo.available,
    open: demo.open,
    opening,
    errorKey: error ? presentDemoError(error) : null,
    explore,
  };
}
