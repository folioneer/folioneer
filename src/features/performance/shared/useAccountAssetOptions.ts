import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { sortedByName } from "@/ui/format/choiceOptions";
import type { accountPerformanceGateway } from "../gateway";
import {
  type AssetScopeOption,
  presentAccountPerformanceError,
  presentAssetScopeOptions,
  presentClosedAssetScopeOptions,
} from "./presenter";

type ReadHoldings = typeof accountPerformanceGateway.getAccountHoldings;

/** The assets of an account a performance is read for, by name (F34). */
interface AccountAssetOptions {
  /** Active non-cash holdings (PRF-080, PRF-082). */
  held: AssetScopeOption[];
  /** The assets the account no longer holds (PRF-081). */
  closed: AssetScopeOption[];
}

const NONE: AccountAssetOptions = { held: [], closed: [] };

/** PRF-080 — reads what an account holds and held, for the asset choice; nothing without one. */
export function useAccountAssetOptions(
  accountId: string | null,
  readHoldings: ReadHoldings,
): AccountAssetOptions {
  const [options, setOptions] = useState<AccountAssetOptions>(NONE);
  const showSnackbar = useSnackbar();
  const { t, i18n } = useTranslation();

  useEffect(() => {
    let isMounted = true;
    setOptions(NONE);
    if (accountId === null) return;
    (async () => {
      try {
        const result = await readHoldings(accountId);
        if (!isMounted) return;
        if (result.status === "ok") {
          setOptions({
            held: presentAssetScopeOptions(result.data),
            closed: presentClosedAssetScopeOptions(result.data),
          });
        } else {
          logger.error("[useAccountAssetOptions] holdings fetch failed", result.error);
          // F27 — surface the asset-selector load failure instead of a silently empty selector.
          const message = presentAccountPerformanceError(result.error);
          showSnackbar(t(message.key, message.vars), "error");
        }
      } catch (err) {
        if (!isMounted) return;
        logger.error("[useAccountAssetOptions] holdings fetch threw", { error: err });
        showSnackbar(t("account_performance.error.database_error"), "error");
      }
    })();
    return () => {
      isMounted = false;
    };
  }, [accountId, readHoldings, showSnackbar, t]);

  return useMemo(() => {
    const byName = (assets: AssetScopeOption[]) =>
      sortedByName(assets, (option) => option.assetName, i18n.language);
    return { held: byName(options.held), closed: byName(options.closed) };
  }, [options, i18n.language]);
}
