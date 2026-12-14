import { useCallback, useEffect, useState } from "react";
import type { VersionInstallError } from "@/bindings";
import { logger } from "@/lib/logger";
import { installLastVersion, onVersionProgress, openDownloadPage } from "../gateway";

/**
 * UPD-042, UPD-045, UPD-046 — installs the version that last opened the portfolio as soon as it is
 * shown: by itself when `automatic`, which the core tries once a launch, else as the user asked.
 * The application restarts by itself; only a refusal is answered.
 */
export function useVersionInstall(automatic: boolean) {
  // `null` while it is being installed.
  const [refused, setRefused] = useState<VersionInstallError["code"] | null>(null);
  // The attempt under way; only the first one can be automatic.
  const [attempt, setAttempt] = useState(0);
  // `null` until something is downloaded: the installer may be on this computer.
  const [percent, setPercent] = useState<number | null>(null);
  const [pageRefused, setPageRefused] = useState(false);
  const byItself = automatic && attempt === 0;

  useEffect(() => {
    const unlisten = onVersionProgress(setPercent);
    return () => {
      unlisten.then((stop) => stop()).catch(() => {});
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    const refuse = (code: VersionInstallError["code"]) => {
      if (!cancelled) setRefused(code);
    };
    // The StrictMode of a development build mounts twice: the second one alone installs.
    const asked = setTimeout(() => {
      logger.info("[VersionInstall] started", { automatic: byItself, attempt });
      installLastVersion(byItself)
        .then((result) => {
          if (result.status === "ok") return;
          logger.warn("[VersionInstall] refused", { code: result.error.code });
          refuse(result.error.code);
        })
        .catch((error) => {
          logger.error("[VersionInstall] threw", { error });
          refuse("InstallationFailed");
        });
    }, 0);
    return () => {
      cancelled = true;
      clearTimeout(asked);
    };
  }, [attempt, byItself]);

  const retry = useCallback(() => {
    setRefused(null);
    setPercent(null);
    setAttempt((last) => last + 1);
  }, []);

  const openPage = useCallback(async (language: string) => {
    setPageRefused(false);
    try {
      const result = await openDownloadPage(language.startsWith("fr"));
      setPageRefused(result.status === "error");
    } catch (error) {
      logger.error("[VersionInstall] opening the download page threw", { error });
      setPageRefused(true);
    }
  }, []);

  return { refused, percent, byItself, pageRefused, retry, openPage };
}
