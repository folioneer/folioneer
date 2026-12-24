import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { OutdatedHoldingPrice } from "@/bindings";
import { useToday } from "@/lib/useToday";
import { type OutdatedPriceRow, toOutdatedPriceRow } from "../shared/outdatedPrices";

interface UseOutdatedPricesResult {
  /** Asked for, and there is still an outdated price to show. */
  isOpen: boolean;
  /** In the order the core gives them, the oldest price first. */
  rows: OutdatedPriceRow[];
  open: () => void;
  close: () => void;
}

/** MKT-209 — the list of the outdated prices the total counts, opened from its chip. */
export function useOutdatedPrices(prices: OutdatedHoldingPrice[]): UseOutdatedPricesResult {
  const { i18n } = useTranslation();
  const today = useToday();
  const [asked, setAsked] = useState(false);
  const rows = useMemo(
    () => prices.map((price) => toOutdatedPriceRow(price, i18n.language, today)),
    [prices, i18n.language, today],
  );
  // Nothing left to list closes it for good: a price outdated later does not open it again.
  if (asked && rows.length === 0) setAsked(false);
  const open = useCallback(() => setAsked(true), []);
  const close = useCallback(() => setAsked(false), []);
  return { isOpen: asked && rows.length > 0, rows, open, close };
}
