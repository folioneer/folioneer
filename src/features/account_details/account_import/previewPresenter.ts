import type { AccountError, AssetLookupResult, AssetRead, PreviewRow, RowReason } from "@/bindings";
import { formatExactQuantity } from "@/lib/shownFigures";
import type { I18nMessage } from "@/ui/format/i18n";
import { OPERATION_TYPE_LABELS } from "./presenter";

export type RowTone = "ready" | "neutral" | "unknown" | "rejected";

/** A row of the preview as the table shows it (IMP-066): figures still in micro-units. */
export interface PreviewRowView {
  line: number;
  status: I18nMessage;
  tone: RowTone;
  date: string | null;
  /** The operation's label key, or the file's own label when it is not imported. */
  operation: I18nMessage | null;
  assetName: string | null;
  quantity: number | null;
  amount: number | null;
  /** The amount's currency: the file's own (IMP-030), null for the account's, empty when it is
   * not known — the asset is in another currency and the file names none (IMP-037). */
  amountCurrency: string | null;
  /** The deposit a purchase needs (IMP-038). */
  funding: number | null;
  /** The date of the cash transfer it is, when it is not the row's (IMP-036B). */
  transferDate: string | null;
  /** The cash there is for a row refused for lack of it, on its date or later (CSH-081). */
  cashShort: number | null;
  note: I18nMessage | null;
  /** IMP-067 — the row's status opens its unknown asset's step; not when it reads nothing. */
  opensAsset: boolean;
}

const TWO_DECIMALS = { minimumFractionDigits: 2, maximumFractionDigits: 2 };

/** NUM-014 — an amount in a currency, plain when it is empty; a file's free text that is no currency
 * code is written as given. */
export function moneyOf(micros: number, currency: string, locale: string): string {
  const amount = micros / 1_000_000;
  // Mixed case is no code: `GBp` is pence, which would read as pounds.
  if (/^([A-Z]{3}|[a-z]{3})$/.test(currency)) {
    return new Intl.NumberFormat(locale, {
      style: "currency",
      currency,
      ...TWO_DECIMALS,
    }).format(amount);
  }
  const plain = new Intl.NumberFormat(locale, TWO_DECIMALS).format(amount);
  return currency ? `${plain} ${currency}` : plain;
}

const assetNameOf = (asset: AssetRead) => asset.name ?? asset.reference ?? asset.isin;

function refusalToI18n(refusal: AccountError): I18nMessage {
  switch (refusal.code) {
    case "Oversell":
      return {
        key: "account_import.reason_over_held",
        vars: { held: formatExactQuantity(refusal.available) },
      };
    case "ClosedPosition":
      return { key: "account_import.reason_none_held" };
    case "CascadingOversell":
      return { key: "transaction.error_later_left_short" };
    case "InsufficientCash":
      return { key: "account_import.reason_no_cash" };
    // ACC-061B — the only archived account a row meets is one a transfer went to.
    case "ArchivedAccount":
      return {
        key: "account_import.reason_archived_cost",
        vars: { account: refusal.account_name },
      };
    case "AmountOutOfRange":
    case "UnitPriceOutOfRange":
    case "QuantityOutOfRange":
      return { key: "account_import.reason_past_limit" };
    default:
      return { key: `error.${refusal.code}` };
  }
}

/** F27 — why a row is rejected (IMP-030, IMP-035, IMP-037). */
export function rowReasonToI18n(reason: RowReason): I18nMessage {
  switch (reason.code) {
    case "OtherCurrency":
      return { key: "account_import.reason_other_currency" };
    case "AssetNotHeld":
      return { key: "account_import.reason_not_held" };
    case "ManualEntry":
      return refusalToI18n(reason.refusal);
    case "Unread": {
      const { rejection } = reason;
      switch (rejection.code) {
        case "LineTooShort":
          return { key: "account_import.reason_line_too_short" };
        case "OperationTypeMissing":
          return { key: "account_import.reason_no_type", vars: { label: rejection.label } };
        case "DateUnreadable":
          return { key: "account_import.reason_date", vars: { column: rejection.column } };
        case "FigureUnreadable":
          return { key: "account_import.reason_figure", vars: { column: rejection.column } };
        case "FigureMissing":
          return {
            key: "account_import.reason_figure_missing",
            vars: { field: rejection.field },
          };
        case "QuantityZero":
          return { key: "account_import.reason_quantity_zero" };
        case "TradeTaxUnpaired":
          return { key: "account_import.reason_tax_unpaired" };
      }
    }
  }
}

const empty = {
  date: null,
  operation: null,
  assetName: null,
  quantity: null,
  amountCurrency: null,
  funding: null,
  transferDate: null,
  cashShort: null,
  note: null,
  opensAsset: false,
};

function ofOperation(operation: Extract<PreviewRow["status"], { status: "Ready" }>["operation"]) {
  const { figures } = operation;
  return {
    date: operation.date,
    operation: { key: OPERATION_TYPE_LABELS[figures.type] },
    assetName: assetNameOf(operation.asset),
    quantity: "quantity" in figures ? (figures.quantity ?? null) : null,
    amountCurrency: operation.currency,
  };
}

const cashShortOf = (reason: RowReason) =>
  reason.code === "ManualEntry" && reason.refusal.code === "InsufficientCash"
    ? reason.refusal.current_balance_micros
    : null;

/** The table's view of a row (IMP-066). */
export function rowViewOf(row: PreviewRow): PreviewRowView {
  const base = { ...empty, line: row.line, amount: row.amount };
  const { status } = row;
  switch (status.status) {
    case "Ready":
      return {
        ...base,
        ...ofOperation(status.operation),
        status: { key: "account_import.status_ready" },
        tone: "ready",
        funding: status.funding,
      };
    case "AlreadyRecorded":
      return {
        ...base,
        ...ofOperation(status.operation),
        status: { key: "account_import.status_already_recorded" },
        tone: "neutral",
        transferDate: status.transfer_date,
      };
    case "UnknownAsset":
      return {
        ...base,
        ...ofOperation(status.operation),
        status: { key: "account_import.status_unknown_asset" },
        tone: "unknown",
        opensAsset:
          status.asset.isin !== null ||
          status.asset.reference !== null ||
          status.asset.name !== null,
      };
    case "JoinedTradeTax":
      return {
        ...base,
        ...ofOperation(status.operation),
        status: { key: "account_import.status_joined", vars: { line: status.purchase_line } },
        tone: "neutral",
      };
    case "Rejected":
      return {
        ...base,
        ...(status.operation ? ofOperation(status.operation) : {}),
        ...(status.reason.code === "OtherCurrency"
          ? { amountCurrency: status.operation?.currency ?? "" }
          : {}),
        status: { key: "account_import.status_rejected" },
        tone: "rejected",
        cashShort: cashShortOf(status.reason),
        note: rowReasonToI18n(status.reason),
      };
    case "NotImported":
      return {
        ...base,
        date: status.date,
        operation: { key: "account_import.operation_as_read", vars: { label: status.label } },
        assetName: assetNameOf(status.asset),
        status: { key: "account_import.status_not_imported" },
        tone: "neutral",
        note: { key: "account_import.note_not_imported" },
      };
  }
}

/** The table's rows, a joined trade tax in the currency of its purchase (IMP-034). */
export function rowViewsOf(rows: PreviewRow[]): PreviewRowView[] {
  const views = rows.map(rowViewOf);
  const currencies = new Map(views.map((view) => [view.line, view.amountCurrency]));
  return views.map((view, index) => {
    const status = rows[index]?.status;
    return status?.status === "JoinedTradeTax"
      ? {
          ...view,
          amountCurrency: view.amountCurrency ?? currencies.get(status.purchase_line) ?? null,
        }
      : view;
  });
}

/** IMP-052 — the usual asset form, prefilled with what the row read and the account's currency. */
export function assetPrefillOf(asset: AssetRead, currency: string): AssetLookupResult {
  return {
    name: asset.name ?? "",
    reference: asset.reference,
    isin: asset.isin,
    currency,
    asset_class: null,
    exchange: null,
  };
}
