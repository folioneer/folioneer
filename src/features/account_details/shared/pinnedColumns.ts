/** #1528 (the validated mock) — a holdings table is dense: one line a row, narrow margins. */
export const HOLDING_ROW = "group m3-tr h-10";
export const HOLDING_CELL = "m3-td px-3 py-1 whitespace-nowrap";
export const FIGURE_CELL = `${HOLDING_CELL} text-right tabular-nums`;
/** A long title takes two lines, so that a column is hardly wider than its figures. */
export const FIGURE_HEADER = "m3-th px-3 text-right max-w-28";

/**
 * TODO-001 — the Actions and Asset columns stay pinned at the left edge of the holdings
 * tables while the view's content area scrolls sideways. Actions has a fixed width — four 28px
 * buttons, their gaps and the cell padding, and room for its title — so Asset can be pinned
 * right after it. Pinned cells carry an opaque background (tinted like the row on hover) so
 * scrolled columns never show through, and a 1px line drawn inside the Asset cell marks the
 * pinned edge: a collapsed-table border does not travel with a sticky cell.
 */
const PINNED_EDGE =
  "after:absolute after:inset-y-0 after:right-0 after:w-px after:bg-m3-outline/40 after:content-['']";
const PINNED_ROW_BACKGROUND =
  "bg-m3-surface-container-low group-hover:bg-[color-mix(in_srgb,var(--color-m3-on-surface)_6%,var(--color-m3-surface-container-low))]";

export const PINNED_ACTIONS_HEADER =
  "m3-th px-3 sticky left-0 z-30 w-[148px] min-w-[148px] max-w-[148px] hover:bg-m3-surface-container-low";
export const PINNED_ASSET_HEADER = `m3-th px-3 sticky left-[148px] z-30 hover:bg-m3-surface-container-low ${PINNED_EDGE}`;
export const PINNED_ACTIONS_CELL = `${HOLDING_CELL} sticky left-0 z-10 w-[148px] min-w-[148px] max-w-[148px] ${PINNED_ROW_BACKGROUND}`;
export const PINNED_ASSET_CELL = `${HOLDING_CELL} sticky left-[148px] z-10 ${PINNED_ROW_BACKGROUND} ${PINNED_EDGE}`;
