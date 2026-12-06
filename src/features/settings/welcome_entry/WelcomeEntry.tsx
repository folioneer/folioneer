import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { patchModalSearch } from "@/lib/modalSearch";
import { Button } from "@/ui/components/button/Button";

/**
 * #505 (the validated mock) — Settings › General: the welcome opens again on demand, the demo
 * or the first settings; Settings closes first (F31: the shell's mount renders the welcome).
 * Stable id per F25: `settings-open-welcome`.
 */
export function WelcomeEntry({ onOpen }: { onOpen: () => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();

  const open = () => {
    onOpen();
    patchModalSearch(navigate, { modal: "welcome" });
  };

  return (
    <div className="flex flex-wrap items-center justify-between gap-3 pt-2">
      <span className="text-sm text-m3-on-surface">{t("settings.welcome_hint")}</span>
      <Button id="settings-open-welcome" variant="outline" onClick={open}>
        {t("settings.open_welcome")}
      </Button>
    </div>
  );
}
