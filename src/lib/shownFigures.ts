import { displayLocale } from "./displayLocale";
import { decimalToQuantity, MICRO } from "./microUnits";

/**
 * NUM-013, NUM-014 — a figure that is only shown, written in the display language with the
 * decimals its kind calls for. A figure in a form's field is `microUnits.ts`'s.
 */
function write(micros: number, fewest: number, most = fewest): string {
  return new Intl.NumberFormat(displayLocale(), {
    minimumFractionDigits: fewest,
    maximumFractionDigits: most,
  }).format(micros / MICRO);
}

/** An amount, fees, a balance: two decimals. e.g. 1_234_500_000 → "1,234.50" */
export function formatAmount(micros: number): string {
  return write(micros, 2);
}

/** A percentage, without its sign: two decimals. */
export function formatPercent(micros: number): string {
  return write(micros, 2);
}

/** Below a hundredth, a price or a rate shows up to six decimals. */
const SMALL = MICRO / 100;

/**
 * A price: two decimals; those it has up to four below 10, up to six below 0.01.
 * e.g. 112_400_000 → "112.40", 7_485_300 → "7.4853", 12 → "0.000012"
 */
export function formatPrice(micros: number): string {
  const size = Math.abs(micros);
  if (size >= 10 * MICRO) return write(micros, 2);
  return write(micros, 2, size >= SMALL ? 4 : 6);
}

/** An exchange rate: two decimals, those it has up to four, up to six below 0.01. */
export function formatRate(micros: number): string {
  return write(micros, 2, Math.abs(micros) >= SMALL ? 4 : 6);
}

/** NUM-015 — a figure to approve: every decimal it has, and at least two. */
export function formatExactFigure(micros: number): string {
  return write(micros, 2, 6);
}

/** SPL-060 — a split's factor, trimmed. e.g. 20_000_000 → "20", 1_500_000 → "1.5" */
export function formatFactor(micros: number): string {
  return write(micros, 0, 6);
}

/**
 * A yearly fee's percentage read beside a field: cut at four decimals, never rounded up, with
 * all six below a ten-thousandth of a percent so that none reads as zero.
 * e.g. 62_500 → "0.0625", 66_666 → "0.0666", 83 → "0.000083"
 */
export function formatFeeRate(micros: number): string {
  return write(Math.abs(micros) < 100 ? micros : Math.trunc(micros / 100) * 100, 0, 6);
}

/** NUM-015 — a quantity to copy or to approve: every decimal it has, none it has not. */
export function formatExactQuantity(quantity: string): string {
  return new Intl.NumberFormat(displayLocale(), { maximumFractionDigits: 8 }).format(
    quantity as Intl.StringNumericLiteral,
  );
}

/** NUM-014 — the decimals a quantity shows before it is cut. */
const QUANTITY_SHOWN = 4;

/** `quantity` as far as it is shown, and whether some of it is left out. */
function cutQuantity(quantity: string): { kept: string; cut: boolean } {
  const [whole = "0", fraction = ""] = decimalToQuantity(quantity).split(".");
  const zeros = fraction.search(/[1-9]/);
  // Below 0.0001, up to its second digit that is not zero: it never reads as 0.
  const tiny = /^-?0$/.test(whole) && zeros >= QUANTITY_SHOWN;
  const kept = fraction.slice(0, tiny ? zeros + 2 : QUANTITY_SHOWN);
  return { kept: kept ? `${whole}.${kept}` : whole, cut: kept.length < fraction.length };
}

/**
 * NUM-014 — a quantity to read: no useless zero, cut after four decimals and marked as cut.
 * e.g. "20" → "20", "0.01234567" → "0.0123…", "0.00001234" → "0.000012…"
 */
export function formatQuantity(quantity: string): string {
  const { kept, cut } = cutQuantity(quantity);
  return `${formatExactQuantity(kept)}${cut ? "…" : ""}`;
}

/** NUM-014 — the whole of a quantity shown cut; null for one shown whole. */
export function exactWhenCut(quantity: string): string | null {
  return cutQuantity(quantity).cut ? formatExactQuantity(quantity) : null;
}

/** Writes a quantity, cut or whole. */
export type QuantityWriter = (quantity: string) => string;

/** A text as it is shown, and as it reads with its quantities whole. */
export interface ShownText {
  shown: string;
  exact: string;
}

/** NUM-014 — a text that quotes quantities, which `write` writes with the writer it is given. */
export function quoting(write: (quantity: QuantityWriter) => string): ShownText {
  return { shown: write(formatQuantity), exact: write(formatExactQuantity) };
}
