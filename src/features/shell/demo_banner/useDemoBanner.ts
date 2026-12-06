import { useNavigate } from "@tanstack/react-router";
import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { leaveDemo } from "../gateway";

/**
 * DEM-013 — the demo banner's state: shown while the demo is open; "Leave the demo" returns to
 * the user's portfolio, on the accounts page (an account of the demo is not one of the user's).
 * The store re-reads the portfolio on `DemoLeft`.
 */
export function useDemoBanner() {
  const open = useAppStore(selectDemoOpen);
  const navigate = useNavigate();
  const showSnackbar = useSnackbar();
  const { t } = useTranslation();
  const [leaving, setLeaving] = useState(false);

  const leave = useCallback(async () => {
    setLeaving(true);
    try {
      const result = await leaveDemo();
      if (result.status === "error") {
        logger.error("[DemoBanner] leaving the demo failed", { code: result.error.code });
        showSnackbar(t("demo.leave_error"), "error");
        return;
      }
      await navigate({ to: "/accounts" });
    } finally {
      setLeaving(false);
    }
  }, [navigate, showSnackbar, t]);

  return { open, leaving, leave };
}
