import type { Transaction } from "@/bindings";
import { patchModalSearch } from "@/lib/modalSearch";

/**
 * Routes a transaction edit to the correct surface (TRX-036). Cash Deposit/Withdrawal,
 * AccountFee, FreeShares, ManagementFee, Split, Interest, Dividend, ReturnOfCapital and WriteOff corrections open their dedicated
 * modals via the URL-driven modal mount (the generic modal is cash-excluded,
 * CSH-018 / AFE-030 / FSD-040 / FEE-063 / SPL-030 / INT-040 / DIV-040 / ROC-030 / WOF-058); everything else opens the generic
 * edit modal through `openGenericModal`.
 * Any part of a transfer, its fee in kind included, opens the transfer form for the whole
 * transfer (TRF-057); any part of a share exchange, its form for the whole exchange (SHX-030).
 * Shared by the per-asset and account-wide journals so the branching lives in one place.
 */
export function routeEditTransaction(
  navigate: Parameters<typeof patchModalSearch>[0],
  raw: Transaction,
  openGenericModal: (transaction: Transaction) => void,
): void {
  if (raw.transfer_id) {
    patchModalSearch(navigate, { modal: "edit-transfer", editTransferId: raw.transfer_id });
    return;
  }
  if (raw.share_exchange_id) {
    patchModalSearch(navigate, {
      modal: "edit-share-exchange",
      editShareExchangeId: raw.share_exchange_id,
    });
    return;
  }
  switch (raw.transaction_type) {
    case "Deposit":
      patchModalSearch(navigate, {
        modal: "edit-cash-deposit",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    case "Withdrawal":
      patchModalSearch(navigate, {
        modal: "edit-cash-withdrawal",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    case "AccountFee":
      patchModalSearch(navigate, {
        modal: "edit-account-fee",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    case "FreeShares":
      patchModalSearch(navigate, {
        modal: "edit-free-shares",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    case "ManagementFee":
      patchModalSearch(navigate, {
        modal: "edit-management-fee",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    case "Split":
      patchModalSearch(navigate, {
        modal: "edit-split",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    case "Interest":
      patchModalSearch(navigate, {
        modal: "edit-interest",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    case "Dividend":
      patchModalSearch(navigate, {
        modal: "edit-dividend",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    case "ReturnOfCapital":
      patchModalSearch(navigate, {
        modal: "edit-return-of-capital",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    case "WriteOff":
      patchModalSearch(navigate, {
        modal: "edit-write-off",
        editTxId: raw.id,
        editTxAccountId: raw.account_id,
        editTxAssetId: raw.asset_id,
      });
      break;
    default:
      openGenericModal(raw);
  }
}
