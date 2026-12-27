import type { ShareExchangeView } from "@/bindings";
import { formatQuantity, microToFormatted, microToFormattedPrice } from "@/lib/microUnits";
import { formatIsoDateNumeric } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";

/**
 * SHX-052 — the lines of a share exchange's summary, from the core's preview: what is given
 * up and at what cost, what is received and the cost it keeps, and what the cash part
 * realizes. Figures in the account's currency.
 */
export function shareExchangeSummary(
  view: ShareExchangeView,
  givenReference: string,
  receivedReference: string,
  currency: string,
): I18nMessage[] {
  const money = (micros: number) => microToFormatted(micros, 2);
  // SHX-020A / SHX-022A — a spin-off keeps the original and moves the cost it gave.
  if (view.spin_off) {
    return [
      {
        key: "share_exchange.summary_spin_off",
        vars: {
          received: formatQuantity(view.quantity_received),
          receivedReference,
          moved: money(view.cost_given),
          currency,
          givenReference,
        },
      },
    ];
  }
  const moved: I18nMessage = {
    key:
      view.cash_credited === null
        ? "share_exchange.summary_moved_nothing_realized"
        : "share_exchange.summary_moved",
    vars: {
      given: formatQuantity(view.quantity_given),
      givenReference,
      cost: money(view.cost_given),
      received: formatQuantity(view.quantity_received),
      receivedReference,
      kept: money(view.cost_received),
      currency,
    },
  };
  if (view.cash_credited === null) return [moved];
  return [
    moved,
    {
      key: "share_exchange.summary_cash",
      vars: {
        cash: money(view.cash_credited),
        share: money(view.cash_share ?? 0),
        realized: money(view.cash_realized ?? 0),
        currency,
      },
    },
  ];
}

/**
 * SHX-011A — the line under an empty value of the shares received: the price recorded on the
 * date the core took, or that none is recorded; null while the preview is not there.
 */
export function shareExchangeValueHint(
  view: ShareExchangeView | null,
  receivedReference: string,
  isoDate: string,
  currency: string,
  locale: string,
): I18nMessage | null {
  if (view === null) return null;
  const date = formatIsoDateNumeric(isoDate, locale);
  if (view.value_received === null) {
    return { key: "share_exchange.value_none", vars: { reference: receivedReference, date } };
  }
  return {
    key: "share_exchange.value_default",
    vars: {
      reference: receivedReference,
      date,
      value: microToFormattedPrice(view.value_received),
      currency,
    },
  };
}
