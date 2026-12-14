import type { Account, Asset } from "@/bindings";
import type { ModalTarget } from "./types";

/** What a purchase or a sale started from a holding row is recorded on. */
export function holdingModalTarget(
  holding: { assetId: string; assetName: string },
  account: Pick<Account, "name" | "currency"> | undefined,
  accountId: string,
  asset: Pick<Asset, "currency"> | undefined,
): ModalTarget {
  return {
    accountName: account?.name ?? accountId,
    assetId: holding.assetId,
    assetName: holding.assetName,
    assetCurrency: asset?.currency ?? "",
    // TRX-023A — asked for too while a currency is not known: never a silent rate of 1.
    showExchangeRate: !asset || !account || asset.currency !== account.currency,
  };
}
