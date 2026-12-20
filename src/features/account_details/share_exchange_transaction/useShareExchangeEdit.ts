import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ShareExchangeView } from "@/bindings";
import { logger } from "@/lib/logger";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { accountDetailsGateway } from "../gateway";
import { shareExchangeErrorToI18n } from "../shared/takeOutErrors";

export interface ShareExchangeEditLoaded {
  exchange: ShareExchangeView;
  /** What the account holds of the asset given up today, the exchange's given side apart. */
  heldQuantity: string;
}

/**
 * SHX-030 — the exchange read as one (SHX-050), then what its account holds of the asset
 * given up, for the edit form; null while they load. A failed read shows its message and
 * closes the form.
 */
export function useShareExchangeEdit(
  shareExchangeId: string,
  onClose: () => void,
): ShareExchangeEditLoaded | null {
  const { t, i18n } = useTranslation();
  const showSnackbar = useSnackbar();
  const [loaded, setLoaded] = useState<ShareExchangeEditLoaded | null>(null);

  useEffect(() => {
    let cancelled = false;
    const fail = (message: { key: string; vars?: Record<string, string | number> }) => {
      showSnackbar(t(message.key, message.vars), "error");
      onClose();
    };
    void (async () => {
      const read = await accountDetailsGateway.getShareExchange(shareExchangeId);
      if (cancelled) return;
      if (read.status === "error") {
        logger.error("[useShareExchangeEdit] the exchange was not read", { error: read.error });
        fail(shareExchangeErrorToI18n(read.error, "", "", i18n.language).message);
        return;
      }
      const exchange = read.data;
      const details = await accountDetailsGateway.getAccountDetails(exchange.account_id);
      if (cancelled) return;
      if (details.status === "error") {
        logger.error("[useShareExchangeEdit] the holding was not read", { error: details.error });
        fail({ key: `error.${details.error.code}` });
        return;
      }
      const holding = details.data.holdings.find((h) => h.asset_id === exchange.asset_given_id);
      setLoaded({ exchange, heldQuantity: holding?.quantity ?? "0" });
    })();
    return () => {
      cancelled = true;
    };
  }, [shareExchangeId, onClose, showSnackbar, t, i18n.language]);

  return loaded;
}
