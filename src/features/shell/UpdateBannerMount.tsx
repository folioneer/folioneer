import { ofUpdate, ReportProblemButton } from "@/features/problem_report";
import { UpdateBanner, useUpdateBanner } from "@/features/update";
import { useAppStore } from "@/lib/store";

/**
 * R4 — the update banner, in the permanent layout: visible on all pages. REP-015 — a download or
 * an installation that failed is reported from it.
 */
export function UpdateBannerMount() {
  const banner = useUpdateBanner();
  const { failed, version } = banner;
  // The store holds a placeholder until the version is read.
  const appVersion = useAppStore((state) => state.appVersion);
  const running = /^\d/.test(appVersion) ? appVersion : null;
  return (
    <UpdateBanner
      data={banner}
      report={
        failed && (
          <ReportProblemButton
            id="update-banner-report"
            inBanner
            update={ofUpdate(running, version, failed.step, failed.code)}
          />
        )
      }
    />
  );
}
