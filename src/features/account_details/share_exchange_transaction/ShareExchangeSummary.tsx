import { useTranslation } from "react-i18next";
import type { ShareExchangeView } from "@/bindings";
import { formatExactQuantity, formatQuantity, type QuantityWriter } from "@/lib/shownFigures";
import { Quantity } from "@/ui/components/quantity/Quantity";
import { fractionSoldMessage } from "../shared/fractionMessages";
import { shareExchangeSummary } from "../shared/shareExchangeSummary";

interface ShareExchangeSummaryProps {
  view: ShareExchangeView;
  givenReference: string;
  receivedReference: string;
  currency: string;
}

/** SHX-052 — what the exchange moves, from the core's preview, and its Fraction (FRA-025). */
export function ShareExchangeSummary({
  view,
  givenReference,
  receivedReference,
  currency,
}: ShareExchangeSummaryProps) {
  const { t, i18n } = useTranslation();
  const linesOf = (quantity: QuantityWriter) => [
    ...shareExchangeSummary(view, givenReference, receivedReference, currency, quantity),
    ...(view.fraction
      ? [fractionSoldMessage(view.fraction, receivedReference, currency, i18n.language, quantity)]
      : []),
  ];
  const exact = linesOf(formatExactQuantity);
  return (
    <div
      id="share-exchange-summary"
      className="flex flex-col gap-1 rounded-xl bg-m3-surface-container-high px-4 py-3 text-sm"
    >
      {linesOf(formatQuantity).map((line, i) => (
        <p key={line.key} className={i === 0 ? "text-m3-on-surface" : "text-m3-on-surface-variant"}>
          <Quantity shown={t(line.key, line.vars)} exact={t(line.key, exact[i]?.vars)} />
        </p>
      ))}
    </div>
  );
}
