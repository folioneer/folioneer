import type { Account, Asset } from "@/bindings";
import { isCashAsset } from "@/lib/cashAsset";
import { sortedByName } from "@/ui/format/choiceOptions";
import type { AssetScopeOption } from "./presenter";

/** One selectable account scope in the global-performance account selector. */
export interface AccountScopeOption {
  accountId: string;
  accountName: string;
}

/** The account scopes offerable on the global-performance page, by name (F34). */
export function presentAccountScopeOptions(
  accounts: Account[],
  language: string,
): AccountScopeOption[] {
  return sortedByName(
    accounts.map((account) => ({ accountId: account.id, accountName: account.name })),
    (option) => option.accountName,
    language,
  );
}

/**
 * The asset scopes offerable when every account is in scope: the active
 * (non-archived) non-cash assets of the catalog, by name (F34), the PRF-082 cash excluded.
 */
export function presentAssetCatalogOptions(assets: Asset[], language: string): AssetScopeOption[] {
  return sortedByName(
    assets
      .filter((asset) => !asset.is_archived && !isCashAsset(asset.id))
      .map((asset) => ({ assetId: asset.id, assetName: asset.name })),
    (option) => option.assetName,
    language,
  );
}
