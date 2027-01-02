type FigureCurrencyProps = {
  /** The currency of the figure before it; null where it is the account's, which goes unsaid. */
  currency: string | null;
};

/** A figure's currency, after it, where a line mixes two (MKT-143). */
export function FigureCurrency({ currency }: FigureCurrencyProps) {
  if (currency === null) return null;
  return (
    <>
      {" "}
      <span className="text-xs text-m3-on-surface-variant">{currency}</span>
    </>
  );
}
