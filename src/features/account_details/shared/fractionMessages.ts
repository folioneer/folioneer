import type { FractionView, Transaction } from "@/bindings";
import {
  decimalToMicro,
  formatQuantity,
  microToFormatted,
  microToFormattedFactor,
} from "@/lib/microUnits";
import { formatIsoDateNumeric } from "@/ui/format/date";
import type { I18nMessage } from "@/ui/format/i18n";

/**
 * FRA-025 — the core's preview of a Fraction recorded with its operation: the fraction sold,
 * on its date, for its cash, at its cost, and what it realizes.
 */
export function fractionSoldMessage(
  view: FractionView,
  asset: string,
  currency: string,
  locale: string,
): I18nMessage {
  return {
    key: "fraction.summary_sold",
    vars: {
      quantity: formatQuantity(view.quantity),
      asset,
      date: formatIsoDateNumeric(view.date, locale),
      cash: microToFormatted(view.cash, 2),
      cost: microToFormatted(view.cost, 2),
      realized: microToFormatted(view.realized_pnl, 2),
      currency,
    },
  };
}

/** FRA-025 — what is held of the asset once the Fraction is replayed. */
export function fractionHeldMessage(view: FractionView, asset: string): I18nMessage {
  return {
    key: "fraction.summary_held",
    vars: { held: formatQuantity(view.held_after), asset },
  };
}

/**
 * FRA-024A — free shares recorded with their Fraction: the whole entitlement, what was
 * delivered and the fraction sold.
 */
export function freeSharesWithFractionMessage(
  delivered: string,
  view: FractionView,
  asset: string,
  date: string,
  locale: string,
): I18nMessage {
  return {
    key: "fraction.summary_free_shares",
    vars: {
      // FRA-024A — the whole entitlement is the core's.
      total: formatQuantity(view.brought_in ?? view.quantity),
      delivered: formatQuantity(delivered),
      fraction: formatQuantity(view.quantity),
      asset,
      date: formatIsoDateNumeric(date, locale),
    },
  };
}

/**
 * FRA-013A — an operation a Fraction may name, as its choice reads: what it is, its figure
 * (a split's factor, the shares free shares or an exchange brought in) and its date.
 */
export function fractionOperationLabel(operation: Transaction, locale: string): I18nMessage {
  const date = formatIsoDateNumeric(operation.date, locale);
  if (operation.transaction_type === "Split") {
    return {
      key: "fraction.operation_split",
      vars: {
        factor: microToFormattedFactor(
          operation.split_factor ?? decimalToMicro(operation.quantity),
        ),
        date,
      },
    };
  }
  return {
    key:
      operation.transaction_type === "FreeShares"
        ? "fraction.operation_free_shares"
        : "fraction.operation_share_exchange",
    vars: { quantity: formatQuantity(operation.quantity), date },
  };
}
