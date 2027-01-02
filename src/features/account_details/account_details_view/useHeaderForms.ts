import { useMemo } from "react";
import type { Asset, HoldingDetail } from "@/bindings";
import { isCashAsset } from "@/lib/cashAsset";
import { isPositiveQuantity } from "@/lib/microUnits";
import { useOpenOnModalParam } from "@/lib/modalSearch";
import { useFormOpening } from "./useFormOpening";

interface HeaderFormsInput {
  /** An archived account: no form opens. */
  isClosedToRecording: boolean;
  /** Reads the account's details again. */
  retry: () => void;
  holdingDetails: HoldingDetail[];
  cachedAssets: Asset[];
}

/** The forms the account's header opens (#864's mock), but what a holding pays. */
export function useHeaderForms({
  isClosedToRecording,
  retry,
  holdingDetails,
  cachedAssets,
}: HeaderFormsInput) {
  const openBalance = useFormOpening({ isClosedToRecording, retry });
  const accountImport = useFormOpening({ isClosedToRecording, retry });
  const freeShares = useFormOpening({ isClosedToRecording, retry });
  const managementFee = useFormOpening({ isClosedToRecording, retry });
  const interest = useFormOpening({ isClosedToRecording, retry });
  // #1030 — the first steps' "Enter today's positions" and "Import a file".
  useOpenOnModalParam("opening-balance", openBalance.handleOpen);
  useOpenOnModalParam("account-import", accountImport.handleOpen);

  // INT-020/023 — candidate assets for the interest modal: the account's cash
  // line (always a valid interest target, even at a zero balance) plus the
  // active non-cash holdings whose asset carries the `interest_bearing` flag
  // (AST-024). The holding detail does not carry the flag, so it is resolved
  // from the cached asset catalog. Memoized so the
  // form's options keep their reference on every render of the page.
  const interestEligibleHoldings = useMemo(() => {
    const interestBearingByAssetId = new Map(
      cachedAssets.map((asset) => [asset.id, asset.interest_bearing]),
    );
    return holdingDetails
      .filter(
        (h) =>
          isCashAsset(h.asset_id) ||
          (isPositiveQuantity(h.quantity) && interestBearingByAssetId.get(h.asset_id) === true),
      )
      .map((h) => ({
        assetId: h.asset_id,
        assetName: h.asset_name,
        assetCurrency: h.asset_currency,
      }));
  }, [holdingDetails, cachedAssets]);

  return {
    interestEligibleHoldings,
    openBalanceOpen: openBalance.open,
    handleOpenBalanceOpen: openBalance.handleOpen,
    handleOpenBalanceClose: openBalance.handleClose,
    handleOpenBalanceSuccess: openBalance.handleSuccess,
    importOpen: accountImport.open,
    handleImportOpen: accountImport.handleOpen,
    handleImportClose: accountImport.handleClose,
    freeSharesOpen: freeShares.open,
    handleFreeSharesOpen: freeShares.handleOpen,
    handleFreeSharesClose: freeShares.handleClose,
    handleFreeSharesSuccess: freeShares.handleSuccess,
    managementFeeOpen: managementFee.open,
    handleManagementFeeOpen: managementFee.handleOpen,
    handleManagementFeeClose: managementFee.handleClose,
    handleManagementFeeSuccess: managementFee.handleSuccess,
    interestOpen: interest.open,
    handleInterestOpen: interest.handleOpen,
    handleInterestClose: interest.handleClose,
    handleInterestSuccess: interest.handleSuccess,
  };
}
