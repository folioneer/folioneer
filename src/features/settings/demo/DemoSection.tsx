import { Eye } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { useDemoSection } from "./useDemoSection";

/**
 * #506 (the validated mock) — Settings › Your data: the demo, an invented portfolio to see what
 * the application shows before entering anything. Disabled when no demo exists for the
 * portfolio's country (DEM-011) or while it is open. Stable ids per F25:
 * `settings-open-demo`, `settings-demo-unavailable`, `settings-demo-error`.
 */
export function DemoSection({ onOpened }: { onOpened: () => void }) {
  const { t } = useTranslation();
  const { available, open, opening, errorKey, explore } = useDemoSection(onOpened);

  useEffect(() => {
    logger.info("[DemoSection] mounted");
  }, []);

  return (
    <section
      aria-labelledby="settings-demo-title"
      className="flex flex-col gap-3 border-t border-m3-outline/20 pt-4"
    >
      <h3 id="settings-demo-title" className="text-sm font-medium text-m3-on-surface">
        {t("settings.demo.title")}
      </h3>
      <p className="text-sm text-m3-on-surface-variant">{t("settings.demo.description")}</p>
      <div>
        <Button
          id="settings-open-demo"
          variant="tonal"
          icon={<Eye size={16} />}
          onClick={() => void explore()}
          disabled={!available || open || opening}
          loading={opening}
        >
          {t("settings.demo.action_explore")}
        </Button>
      </div>
      {!available && (
        <p id="settings-demo-unavailable" className="text-sm text-m3-on-surface-variant">
          {t("settings.demo.not_available")}
        </p>
      )}
      {errorKey && (
        <p id="settings-demo-error" role="alert" className="text-sm text-m3-error">
          {t(errorKey)}
        </p>
      )}
    </section>
  );
}
