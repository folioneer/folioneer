import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { archivingGateway } from "./gateway";
import { unarchiveErrorToI18n } from "./presenter";

/**
 * ACC-063 — unarchives the account of the page, once at a time; a refusal is told in a
 * snackbar.
 */
export function useUnarchiveAccount(accountId: string) {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const [isUnarchiving, setIsUnarchiving] = useState(false);
  const unarchive = useCallback(async () => {
    setIsUnarchiving(true);
    try {
      const result = await archivingGateway.unarchiveAccount(accountId);
      if (result.status === "ok") return;
      const message = unarchiveErrorToI18n(result.error);
      showSnackbar(t(message.key, message.vars), "error");
    } catch (error) {
      logger.error("[useUnarchiveAccount] the account could not be unarchived", { error });
      showSnackbar(t("error.Unknown"), "error");
    } finally {
      setIsUnarchiving(false);
    }
  }, [accountId, showSnackbar, t]);
  return { unarchive, isUnarchiving };
}
