interface QuantityProps {
  /** As it is shown, cut where it is too long. */
  shown: string;
  /** The whole of what is shown; null, or the same text, when nothing is cut. */
  exact: string | null;
}

/** NUM-014 — a quantity, or a text that quotes one; cut, its exact value is read on hover. */
export function Quantity({ shown, exact }: QuantityProps) {
  if (exact === null || exact === shown) return shown;
  return (
    <span title={exact}>
      <span aria-hidden="true">{shown}</span>
      <span className="sr-only">{exact}</span>
    </span>
  );
}
