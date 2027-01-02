import type {
  ArchiveAssetError,
  Asset,
  AssetClass,
  AssetError,
  AssetInvalidReason,
  AssetKind,
  AssetListLine,
  Exchange,
  OtherListing,
  UpdateAssetError,
} from "@/bindings";
import { exactWhenCut, formatExactQuantity, formatQuantity } from "@/lib/shownFigures";
import type { I18nMessage } from "@/ui/format/i18n";

/**
 * F27 — Maps any asset-BC mutation error (add / update / archive / unarchive)
 * to an i18n key + interpolation vars. Pure function, no React, no useTranslation.
 *
 * Handles the codes reachable for these commands; the wrapped `AccountError` is a
 * BC-wide union, so any unreachable variant falls through to `error.Unknown`. A refusal
 * for an asset that already exists (AST-032) names it with what tells it apart, read from
 * `assets` when the existing asset is among them.
 */
export function assetMutationErrorToI18n(
  err: AssetError | ArchiveAssetError,
  assets: readonly Asset[] = [],
): I18nMessage {
  switch (err.code) {
    case "AssetAlreadyExists": {
      const existing = assets.find((asset) => asset.id === err.existing_id);
      return {
        key: "error.AssetAlreadyExists",
        vars: {
          existing_name: existing
            ? `${existing.name} (${describeListing(existing)})`
            : err.existing_name,
        },
      };
    }
    case "Archived":
    case "CashAssetNotEditable":
    case "AssetNotFound":
    case "DatabaseError":
    case "AccountNotFound":
    case "NameAlreadyExists":
    case "ActiveHoldings":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}

/** What the asset form holds, field by field. */
export interface AssetFields {
  name: string;
  reference: string;
  isin: string;
  class: AssetClass;
  currency: string;
  risk_level: number;
  exchange: Exchange | null;
  /** AST-024 — whether the asset is an eligible Interest-credit target. */
  interest_bearing: boolean;
}

export type AssetFieldErrors = Partial<Record<keyof AssetFields, I18nMessage>>;

/** A refused creation or edit: what each field to correct says, and what is about no field. */
export interface AssetRefusal {
  fields: AssetFieldErrors;
  error: I18nMessage | null;
}

/** The field a reason is about — exhaustive, so a new reason is caught at compile time. */
function fieldOf(reason: AssetInvalidReason): keyof AssetFields {
  switch (reason.code) {
    case "NameEmpty":
      return "name";
    case "ReferenceEmpty":
      return "reference";
    case "ClassNotAllowed":
      return "class";
    case "InvalidCurrency":
      return "currency";
    case "InvalidRiskLevel":
      return "risk_level";
    case "IsinRequired":
    case "IsinNotAllowed":
    case "InvalidIsinFormat":
      return "isin";
    case "ExchangeNotAllowed":
    case "InvalidExchange":
      return "exchange";
    case "InterestNotAllowed":
      return "interest_bearing";
  }
}

function reasonToI18n(reason: AssetInvalidReason, kind: AssetKind): I18nMessage {
  switch (reason.code) {
    case "ReferenceEmpty":
      return { key: `asset.field_error.ReferenceEmpty.${kind}` };
    case "InvalidCurrency":
      if (!reason.currency.trim()) return { key: "asset.field_error.CurrencyEmpty" };
      return { key: "asset.field_error.InvalidCurrency", vars: { currency: reason.currency } };
    case "InvalidExchange":
      return {
        key: "asset.field_error.InvalidExchange",
        vars: { exchange_code: reason.exchange_code },
      };
    default:
      return { key: `asset.field_error.${reason.code}` };
  }
}

/**
 * AST-014, AST-043 — a refused creation or edit in the asset form's words: a message for each
 * field to correct, the currency an asset that has a transaction keeps (AST-042) included, and
 * any other refusal beside the actions.
 */
export function assetRefusalToI18n(
  err: AssetError | UpdateAssetError,
  kind: AssetKind,
  assets: readonly Asset[] = [],
): AssetRefusal {
  if (err.code === "AssetInvalid") {
    const fields: AssetFieldErrors = {};
    for (const reason of err.reasons) fields[fieldOf(reason)] = reasonToI18n(reason, kind);
    return { fields, error: null };
  }
  if (err.code === "CurrencyNotEditable") {
    return { fields: { currency: { key: "asset.edit_error_currency_kept" } }, error: null };
  }
  return { fields: {}, error: assetMutationErrorToI18n(err, assets) };
}

/** AST-014 — the messages still to show: a field's goes once what it holds is not what was sent. */
export function fieldErrorsToShow(
  errors: AssetFieldErrors,
  sent: AssetFields,
  held: AssetFields,
): AssetFieldErrors {
  return Object.fromEntries(
    Object.entries(errors).filter(([field]) => {
      const name = field as keyof AssetFields;
      return sent[name] === held[name];
    }),
  );
}

/** Returns a localised label for an asset class — WEB-031.
 *  Exhaustive switch ensures new variants are caught at compile time. */
export function formatAssetClass(assetClass: AssetClass, t: (key: string) => string): string {
  switch (assetClass) {
    case "Cash":
      return t("asset.class.Cash");
    case "Bonds":
      return t("asset.class.Bonds");
    case "RealEstate":
      return t("asset.class.RealEstate");
    case "MutualFunds":
      return t("asset.class.MutualFunds");
    case "ETF":
      return t("asset.class.ETF");
    case "ETP":
      return t("asset.class.ETP");
    case "Stocks":
      return t("asset.class.Stocks");
    case "DigitalAsset":
      return t("asset.class.DigitalAsset");
    case "Derivatives":
      return t("asset.class.Derivatives");
  }
}

/** What tells one asset from another with the same name: its reference, exchange and currency. */
export function describeListing(
  listing: Pick<Asset, "reference" | "exchange" | "currency"> | OtherListing,
): string {
  const exchange = listing.exchange ? ` · ${listing.exchange.label}` : "";
  return `${listing.reference}${exchange} · ${listing.currency}`;
}

/**
 * window.md § assets-list — the other listings of an asset's instrument, as the table shows them: one in
 * full; several as the first followed by an ellipsis, the whole list being the hint.
 */
export function presentOtherListings(
  others: readonly OtherListing[],
): { shown: string; hint: string } | null {
  const [first, ...rest] = others.map(describeListing);
  if (first === undefined) return null;
  return {
    shown: rest.length === 0 ? first : `${first}, …`,
    hint: [first, ...rest].join("\n"),
  };
}

/**
 * AST-045 — the quantity held, and on hover the accounts that hold it, one a line, after the
 * exact quantity where it is cut (NUM-014); a dash when no account holds the asset.
 */
export function presentHeld(
  listing: Pick<AssetListLine, "quantity" | "held_in">,
  t: (key: string, vars: { account: string; quantity: string }) => string,
): { shown: string; hint: string | null } {
  if (listing.quantity === null) return { shown: "—", hint: null };
  const exact = exactWhenCut(listing.quantity);
  const accounts = listing.held_in.map((held) =>
    t("asset.held_in", {
      account: held.account_name,
      quantity: formatExactQuantity(held.quantity),
    }),
  );
  return {
    shown: formatQuantity(listing.quantity),
    hint: (exact === null ? accounts : [exact, ...accounts]).join("\n"),
  };
}

/** The i18n key of a kind's name — exhaustive, so a new kind is caught at compile time. */
export function assetKindLabelKey(kind: AssetKind): string {
  switch (kind) {
    case "Listed":
      return "asset.kind.Listed";
    case "Crypto":
      return "asset.kind.Crypto";
    case "Custom":
      return "asset.kind.Custom";
    case "Cash":
      return "asset.kind.Cash";
  }
}

/** The i18n key of the line saying what a kind means. */
export function assetKindSaysKey(kind: AssetKind): string {
  switch (kind) {
    case "Listed":
      return "asset.kind_says.Listed";
    case "Crypto":
      return "asset.kind_says.Crypto";
    case "Custom":
      return "asset.kind_says.Custom";
    case "Cash":
      return "asset.kind_says.Cash";
  }
}

/** The i18n key of the reference field's label: what the reference is for that kind. */
export function referenceLabelKey(kind: AssetKind): string {
  switch (kind) {
    case "Listed":
      return "asset.form_reference_label_listed";
    case "Crypto":
      return "asset.form_reference_label_crypto";
    case "Custom":
    case "Cash":
      return "asset.form_reference_label";
  }
}

/** The i18n key of the currency field's label: a crypto asset is quoted in a currency. */
export function currencyLabelKey(kind: AssetKind): string {
  return kind === "Crypto" ? "asset.form_currency_label_crypto" : "asset.form_currency_label";
}
