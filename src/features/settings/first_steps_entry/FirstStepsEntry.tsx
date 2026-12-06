import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";

/**
 * #1030 (the validated mock) — Settings › General: "First steps" back in the drawer once hidden
 * or finished; Settings closes and its page opens. Shown only while the entry is out of the
 * drawer. Stable id per F25: `settings-show-first-steps`.
 */
export function FirstStepsEntry({ onOpen }: { onOpen: () => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const inMenu = useAppStore((state) => state.firstStepsInMenu);
  const showFirstSteps = useAppStore((state) => state.showFirstSteps);

  if (inMenu) return null;

  const show = () => {
    showFirstSteps();
    onOpen();
    navigate({ to: "/first-steps" });
  };

  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <span className="text-sm text-m3-on-surface">{t("settings.first_steps_hint")}</span>
      <Button id="settings-show-first-steps" variant="outline" onClick={show}>
        {t("settings.show_first_steps")}
      </Button>
    </div>
  );
}
