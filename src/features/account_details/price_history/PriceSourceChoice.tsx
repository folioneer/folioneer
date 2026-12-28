import { useTranslation } from "react-i18next";
import { CheckboxField } from "@/ui/components/field/CheckboxField";
import { useCachedAssets } from "../gateway";

interface PriceSourceChoiceProps {
  assetId: string;
  /** MKT-156, MKT-157 — changes the choice, which takes effect at once. */
  onToggle: (assetId: string, currentlyBlocked: boolean) => void;
}

/** MKT-150 — whether the asset's price is fetched, or typed by hand. */
export function PriceSourceChoice({ assetId, onToggle }: PriceSourceChoiceProps) {
  const { t } = useTranslation();
  const asset = useCachedAssets().find((a) => a.id === assetId);
  const isTypedByHand = asset?.price_refresh_blocked ?? false;
  return (
    <CheckboxField
      id="price-history-fetch-automatically"
      label={t("price_history.fetch_automatically")}
      description={t("price_history.fetch_automatically_hint")}
      checked={!isTypedByHand}
      onChange={() => onToggle(assetId, isTypedByHand)}
    />
  );
}
