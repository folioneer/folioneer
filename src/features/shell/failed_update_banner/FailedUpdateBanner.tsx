import { useTranslation } from "react-i18next";
import { ofFailedUpdate, ReportProblemButton } from "@/features/problem_report";
import { forgetFailedUpdate, getFailedUpdate } from "../gateway";
import { ToldOnceBanner } from "../told_once/ToldOnceBanner";
import { useToldOnce } from "../told_once/useToldOnce";

/**
 * UPD-047, #1125 (the validated mock) — once: the update that failed, told by the version used
 * before. Stable ids per F25: `failed-update-banner`, `failed-update-report`, `failed-update-dismiss`.
 */
export function FailedUpdateBanner() {
  const { t } = useTranslation();
  const { told, dismiss } = useToldOnce("FailedUpdateBanner", getFailedUpdate, forgetFailedUpdate);
  if (told === null) return null;
  return (
    <ToldOnceBanner
      id="failed-update-banner"
      dismissId="failed-update-dismiss"
      onDismiss={dismiss}
      action={
        <ReportProblemButton
          id="failed-update-report"
          variant="primary"
          inBanner
          update={ofFailedUpdate(told)}
        />
      }
    >
      {t("blocked_start.update_failed", { version: told.version })}
    </ToldOnceBanner>
  );
}
