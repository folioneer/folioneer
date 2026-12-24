import { useTranslation } from "react-i18next";
import { formatQuantity, microToFormattedPrice } from "@/lib/microUnits";
import type { ShareExchangeTarget } from "./useShareExchange";

interface ShareExchangeHoldingProps {
  target: ShareExchangeTarget;
  /** What the account holds of it, as decimal text; a correction adds back what it gave up. */
  heldQuantity: string;
}

/**
 * window.md § share-exchange-form — the holding the form is about, on its first line; a spin-off
 * corrected has no average price to show (SHX-030A).
 */
export function ShareExchangeHolding({ target, heldQuantity }: ShareExchangeHoldingProps) {
  const { t } = useTranslation();
  const held = {
    quantity: formatQuantity(heldQuantity),
    reference: target.assetReference,
    account: target.accountName,
  };
  return (
    <p id="share-exchange-holding" className="text-sm text-m3-on-surface">
      {t("write_off.asset_label")} <span className="font-semibold">{target.assetName}</span>
      {" · "}
      {target.averagePriceMicro === null
        ? t("share_exchange.holding_without_price", held)
        : t("transfer.holding_line", {
            ...held,
            price: microToFormattedPrice(target.averagePriceMicro),
          })}
    </p>
  );
}
