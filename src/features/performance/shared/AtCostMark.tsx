import { Info } from "lucide-react";
import { useTranslation } from "react-i18next";
import { namedAssets } from "./namedAssets";

interface AtCostMarkProps {
  id: string;
  /** The holdings one period counts at their cost, in their order. */
  names: string[];
}

/** PRF-028 — the mark before a period's end value; the holdings are read on hover. */
export function AtCostMark({ id, names }: AtCostMarkProps) {
  const { t, i18n } = useTranslation();
  if (names.length === 0) return null;
  const label = t("account_performance.at_cost_mark", namedAssets(names, i18n.language));
  return (
    <span id={id} title={label} className="text-m3-on-surface-variant">
      <Info size={14} aria-hidden="true" />
      <span className="sr-only">{label}</span>
    </span>
  );
}
