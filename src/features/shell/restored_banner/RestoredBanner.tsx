import { X } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { IconButton } from "@/ui/components";
import { restoredMessage } from "../blocked_start/presenter";
import { useRestoredBanner } from "./useRestoredBanner";

/**
 * UPD-047, #1125 (the validated mock) — under the header, once: the portfolio restored before it
 * was open. Stable ids per F25: `restored-banner`, `restored-dismiss`.
 */
export function RestoredBanner() {
  const { t, i18n } = useTranslation();
  const { restored, dismiss } = useRestoredBanner();

  useEffect(() => {
    logger.info("[RestoredBanner] mounted");
  }, []);

  if (restored === null) return null;

  const message = restoredMessage(restored, i18n.language);
  return (
    <div
      id="restored-banner"
      role="status"
      className="w-full bg-m3-secondary-container text-m3-on-secondary-container px-4 py-2 flex min-h-[48px] items-center justify-between gap-4 text-sm shrink-0"
    >
      <span>{t(message.key, message.vars)}</span>
      <IconButton
        id="restored-dismiss"
        size="sm"
        variant="ghost"
        icon={<X size={16} />}
        aria-label={t("action.close")}
        onClick={dismiss}
      />
    </div>
  );
}
