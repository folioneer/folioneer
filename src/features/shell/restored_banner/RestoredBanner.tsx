import { useTranslation } from "react-i18next";
import { ofRestore, ReportProblemButton } from "@/features/problem_report";
import { restoredMessage } from "../blocked_start/presenter";
import { forgetRestoredAtStart, getRestoredAtStart } from "../gateway";
import { ToldOnceBanner } from "../told_once/ToldOnceBanner";
import { useToldOnce } from "../told_once/useToldOnce";

/**
 * UPD-047, #1125 (the validated mock) — once: the portfolio restored before it was open. Stable
 * ids per F25: `restored-banner`, `restored-report`, `restored-dismiss`.
 */
export function RestoredBanner() {
  const { t, i18n } = useTranslation();
  const { told, dismiss } = useToldOnce(
    "RestoredBanner",
    getRestoredAtStart,
    forgetRestoredAtStart,
  );
  if (told === null) return null;

  const message = restoredMessage(told, i18n.language);
  return (
    <ToldOnceBanner
      id="restored-banner"
      dismissId="restored-dismiss"
      onDismiss={dismiss}
      action={
        <ReportProblemButton
          id="restored-report"
          variant="primary"
          inBanner
          update={ofRestore(told)}
        />
      }
    >
      {t(message.key, message.vars)}
    </ToldOnceBanner>
  );
}
