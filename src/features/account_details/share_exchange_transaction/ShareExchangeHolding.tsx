import { useTranslation } from "react-i18next";
import { formatQuantity, microToFormattedPrice } from "@/lib/microUnits";
import type { ShareExchangeTarget } from "./useShareExchange";

interface ShareExchangeHoldingProps {
  target: ShareExchangeTarget;
  /** What the account holds of it, as decimal text; a correction adds back what it gave up. */
  heldQuantity: string;
}

/** window.md § share-exchange-form — the holding the form is about, on its first line. */
export function ShareExchangeHolding({ target, heldQuantity }: ShareExchangeHoldingProps) {
  const { t } = useTranslation();
  return (
    <p id="share-exchange-holding" className="text-sm text-m3-on-surface">
      {t("write_off.asset_label")} <span className="font-semibold">{target.assetName}</span>
      {" · "}
      {t("transfer.holding_line", {
        quantity: formatQuantity(heldQuantity),
        reference: target.assetReference,
        price: microToFormattedPrice(target.averagePriceMicro),
        account: target.accountName,
      })}
    </p>
  );
}
