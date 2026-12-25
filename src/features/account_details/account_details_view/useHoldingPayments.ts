import { useCallback, useMemo, useState } from "react";
import type { Asset } from "@/bindings";
import type { DividendPayingAsset } from "../dividend_transaction/useDividendTransaction";
import type { ClosedHoldingRowViewModel } from "../shared/presenter";

interface HoldingPaymentsInput {
  /** A past date, or an archived account: no form opens. */
  isClosedToRecording: boolean;
  /** Reads the account's details again. */
  retry: () => void;
  /** The open, non-cash positions. */
  activeNonCashHoldings: DividendPayingAsset[];
  closedHoldings: ClosedHoldingRowViewModel[];
  /** The asset catalog, for a closed position's currency. */
  cachedAssets: Asset[];
}

/** The forms of what a holding pays, opened from the account's header (#864's mock). */
export function useHoldingPayments({
  isClosedToRecording,
  retry,
  activeNonCashHoldings,
  closedHoldings,
  cachedAssets,
}: HoldingPaymentsInput) {
  const [dividendOpen, setDividendOpen] = useState(false);

  // #864's mock — dividend modal state (entered from the header)
  const handleDividendOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setDividendOpen(true);
  }, [isClosedToRecording]);
  const handleDividendClose = useCallback(() => setDividendOpen(false), []);
  const handleDividendSuccess = useCallback(() => {
    setDividendOpen(false);
    retry();
  }, [retry]);
  // #734's mock — "add another" refreshes the data but keeps the modal open.
  const handleDividendRecorded = useCallback(() => {
    retry();
  }, [retry]);

  // #734's mock / DIV-011 — the dividend modal's candidates: the open positions, then the closed
  // ones, since a dividend counts what was held on its date. A closed position's currency
  // comes from the cached asset catalog; one the catalog does not know is left out.
  const dividendPayingAssets = useMemo(() => {
    const currencyByAssetId = new Map(cachedAssets.map((asset) => [asset.id, asset.currency]));
    const closed = closedHoldings.flatMap((h) => {
      const assetCurrency = currencyByAssetId.get(h.assetId);
      return assetCurrency ? [{ assetId: h.assetId, assetName: h.assetName, assetCurrency }] : [];
    });
    return [...activeNonCashHoldings, ...closed];
  }, [activeNonCashHoldings, closedHoldings, cachedAssets]);

  return {
    dividendOpen,
    dividendPayingAssets,
    handleDividendOpen,
    handleDividendClose,
    handleDividendSuccess,
    handleDividendRecorded,
  };
}
