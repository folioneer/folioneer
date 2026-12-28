import { useCallback, useMemo, useState } from "react";
import type { Asset } from "@/bindings";
import type { ClosedHoldingRowViewModel } from "../shared/holdingRowTypes";
import type { PayingAsset } from "../shared/types";

interface HoldingPaymentsInput {
  /** An archived account: no form opens. */
  isClosedToRecording: boolean;
  /** Reads the account's details again. */
  retry: () => void;
  /** The open, non-cash positions. */
  activeNonCashHoldings: PayingAsset[];
  closedHoldings: ClosedHoldingRowViewModel[];
  /** The asset catalog, for a closed position's currency. */
  cachedAssets: Asset[];
}

/** The forms of what a holding pays, opened from the account's header (#864's mock)
 * or, for a dividend, from the holding that pays it (DIV-013). */
export function useHoldingPayments({
  isClosedToRecording,
  retry,
  activeNonCashHoldings,
  closedHoldings,
  cachedAssets,
}: HoldingPaymentsInput) {
  const [dividendOpen, setDividendOpen] = useState(false);
  const [dividendAssetId, setDividendAssetId] = useState("");
  const [returnOfCapitalOpen, setReturnOfCapitalOpen] = useState(false);

  // #864's mock — dividend modal state (entered from the header)
  const handleDividendOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setDividendAssetId("");
    setDividendOpen(true);
  }, [isClosedToRecording]);
  const handleDividendOpenFor = useCallback(
    (assetId: string) => {
      if (isClosedToRecording) return;
      setDividendAssetId(assetId);
      setDividendOpen(true);
    },
    [isClosedToRecording],
  );
  const handleDividendClose = useCallback(() => setDividendOpen(false), []);
  const handleDividendSuccess = useCallback(() => {
    setDividendOpen(false);
    retry();
  }, [retry]);
  // #734's mock — "add another" refreshes the data but keeps the modal open.
  const handleDividendRecorded = useCallback(() => {
    retry();
  }, [retry]);

  // #554's mock — the return of capital's form, entered from the header as the dividend's.
  const handleReturnOfCapitalOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setReturnOfCapitalOpen(true);
  }, [isClosedToRecording]);
  const handleReturnOfCapitalClose = useCallback(() => setReturnOfCapitalOpen(false), []);
  const handleReturnOfCapitalSuccess = useCallback(() => {
    setReturnOfCapitalOpen(false);
    retry();
  }, [retry]);

  // #734's mock / DIV-011 / ROC-011 — the two forms' candidates: the open positions, then the
  // closed ones, since each is judged on what was held on its date. A closed position's
  // currency comes from the cached asset catalog; one the catalog does not know is left out.
  const payingAssets = useMemo(() => {
    const currencyByAssetId = new Map(cachedAssets.map((asset) => [asset.id, asset.currency]));
    const closed = closedHoldings.flatMap((h) => {
      const assetCurrency = currencyByAssetId.get(h.assetId);
      return assetCurrency ? [{ assetId: h.assetId, assetName: h.assetName, assetCurrency }] : [];
    });
    return [...activeNonCashHoldings, ...closed];
  }, [activeNonCashHoldings, closedHoldings, cachedAssets]);

  return {
    dividendOpen,
    dividendAssetId,
    returnOfCapitalOpen,
    payingAssets,
    handleDividendOpen,
    handleDividendOpenFor,
    handleDividendClose,
    handleDividendSuccess,
    handleDividendRecorded,
    handleReturnOfCapitalOpen,
    handleReturnOfCapitalClose,
    handleReturnOfCapitalSuccess,
  };
}
