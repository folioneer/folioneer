import { ExternalLink, Loader2, RotateCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { StartFailure } from "@/bindings";
import { ofStart, ReportProblemButton } from "@/features/problem_report";
import { Button } from "@/ui/components/button/Button";
import { ProgressBar } from "@/ui/components/progress/ProgressBar";
import type { I18nMessage } from "@/ui/format/i18n";
import { BlockedStartLayout, StartText } from "./BlockedStartLayout";
import { byHandMessage, canRetry, naming } from "./presenter";
import { useVersionInstall } from "./useVersionInstall";

interface VersionInstallProps {
  /** What stopped the start: after a failed update it goes back by itself, else the user asked. */
  failure: Exclude<StartFailure, { kind: "NotOpened" }>;
}

/** The download, or the wait for the installation when nothing is downloaded. */
function Installing({ version, percent }: { version: string | null; percent: number | null }) {
  const { t } = useTranslation();
  const say = ({ key, vars }: I18nMessage) => t(key, vars);
  if (percent === null)
    return (
      <p
        id="blocked-start-installing"
        role="status"
        className="text-sm flex items-center gap-2 text-m3-on-surface"
      >
        <Loader2 size={16} className="animate-spin text-m3-primary shrink-0" aria-hidden="true" />
        {say(naming("blocked_start.installing", version))}
      </p>
    );
  return (
    <div id="blocked-start-installing" role="status" className="flex flex-col gap-2 text-sm">
      <div className="flex justify-between text-m3-on-surface">
        <span>{t("update.downloading")}</span>
        <span>{t("update.progress_label", { percent })}</span>
      </div>
      <ProgressBar percent={percent} label={t("update.downloading")} />
      <StartText>{say(naming("blocked_start.restarts", version))}</StartText>
    </div>
  );
}

/**
 * UPD-042, UPD-045, UPD-046, #1125 (the validated mock) — another version takes the place of the
 * running one; refused, it can be tried again or downloaded by hand. Stable ids per F25:
 * `blocked-start-retry`, `blocked-start-download-page`, `blocked-start-error`.
 */
export function VersionInstall({ failure }: VersionInstallProps) {
  const { running, version } = failure;
  const automatic = failure.kind === "PutBack";
  const { t, i18n } = useTranslation();
  const say = ({ key, vars }: I18nMessage) => t(key, vars);
  const { refused, percent, byItself, pageRefused, retry, openPage } = useVersionInstall(automatic);

  let title = "blocked_start.install_newer_title";
  if (automatic)
    title =
      byItself && refused === null
        ? "blocked_start.going_back_title"
        : "blocked_start.install_title";
  const retried = refused !== null && canRetry(refused);
  return (
    <BlockedStartLayout title={say(naming(title, version, { running }))}>
      {retried && (
        <p id="blocked-start-error" role="alert" className="text-sm text-m3-error">
          {say(naming("blocked_start.install_failed", version, { running }))}
        </p>
      )}
      {(byItself || refused !== null) && !retried && (
        <StartText id="blocked-start-message">
          {automatic
            ? t("blocked_start.put_back", { running })
            : say(naming("blocked_start.too_recent", version, { running }))}
        </StartText>
      )}
      {refused === null ? (
        <Installing version={version} percent={byItself ? null : percent} />
      ) : (
        <>
          <StartText id="blocked-start-by-hand">
            {say(byHandMessage(refused, version, running))}
          </StartText>
          {pageRefused && (
            <p id="blocked-start-page-error" role="alert" className="text-sm text-m3-error">
              {t("blocked_start.page_not_opened")}
            </p>
          )}
          <div className="flex flex-wrap gap-3">
            {retried && (
              <Button id="blocked-start-retry" icon={<RotateCw size={16} />} onClick={retry}>
                {t("update.action_retry")}
              </Button>
            )}
            <Button
              id="blocked-start-download-page"
              variant={retried ? "outline" : "primary"}
              icon={<ExternalLink size={16} />}
              onClick={() => void openPage(i18n.language)}
            >
              {t("blocked_start.action_download_page")}
            </Button>
            <ReportProblemButton id="blocked-start-report" update={ofStart(failure, refused)} />
          </div>
        </>
      )}
    </BlockedStartLayout>
  );
}
