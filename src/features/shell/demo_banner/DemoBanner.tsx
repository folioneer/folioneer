import { Eye, LogOut } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { useDemoBanner } from "./useDemoBanner";

/**
 * DEM-012, DEM-013 — under the header while the demo is open: what it is, and the way back to
 * the user's portfolio. Listens to the app store's demo state (`DemoOpened` / `DemoLeft`).
 */
export function DemoBanner() {
  const { t } = useTranslation();
  const { open, leaving, leave } = useDemoBanner();

  useEffect(() => {
    logger.info("[DemoBanner] mounted");
  }, []);

  if (!open) return null;

  return (
    <div
      id="demo-banner"
      role="status"
      className="flex flex-wrap items-center justify-between gap-3 px-6 py-2 bg-m3-tertiary-container text-m3-on-tertiary-container text-sm shrink-0"
    >
      <span className="flex items-center gap-2">
        <Eye size={16} aria-hidden="true" />
        <span>
          <strong>{t("demo.banner_title")}</strong> {t("demo.banner_text")}
        </span>
      </span>
      <Button
        id="demo-leave"
        variant="secondary"
        size="sm"
        icon={<LogOut size={14} />}
        loading={leaving}
        onClick={() => void leave()}
      >
        {t("demo.leave")}
      </Button>
    </div>
  );
}
