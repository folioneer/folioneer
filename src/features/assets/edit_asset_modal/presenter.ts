import type { Asset, UpdateAssetError } from "@/bindings";
import type { I18nMessage } from "@/ui/format/i18n";
import { assetMutationErrorToI18n } from "../shared/presenter";

/**
 * F27 — a refused edit in the edit form's words: its own sentence for the currency an asset
 * that has a transaction keeps (AST-042), the assets' forms' for every other refusal.
 */
export function updateAssetErrorToI18n(
  err: UpdateAssetError,
  assets: readonly Asset[] = [],
): I18nMessage {
  if (err.code === "CurrencyNotEditable") return { key: "asset.edit_error_currency_kept" };
  return assetMutationErrorToI18n(err, assets);
}
