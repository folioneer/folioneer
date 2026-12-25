import { type KeyboardEvent, useLayoutEffect, useRef } from "react";
import type { AccountSummary } from "@/bindings";
import { useRowDrag } from "./useRowDrag";

/**
 * ACC-007 — moves an account among those `shown`: its row dragged by its handle, or the selected
 * row by one place with Alt and an arrow. Nothing moves unless `isMovable`.
 */
export function useAccountMoves(
  shown: AccountSummary[],
  isMovable: boolean,
  move: (id: string, above: string | null, shown: string[]) => void,
) {
  const rows = useRef<HTMLTableSectionElement>(null);
  const ids = shown.map(({ id }) => id);
  const { drag, start } = useRowDrag(rows, (id, above) => move(id, above, ids));

  // A row the browser moves in the page loses the keyboard's focus: it is given back.
  const selected = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (selected.current === null) return;
    document.getElementById(`account-row-${selected.current}`)?.focus();
    selected.current = null;
  });

  /** Whether the key was one that moves the account. */
  const moveByKey = (e: KeyboardEvent, id: string): boolean => {
    const isUp = e.key === "ArrowUp";
    if (!e.altKey || (!isUp && e.key !== "ArrowDown") || e.target !== e.currentTarget) return false;
    e.preventDefault();
    const from = ids.indexOf(id);
    const isAtEnd = from === (isUp ? 0 : ids.length - 1);
    if (isMovable && !isAtEnd) {
      selected.current = id;
      move(id, ids[isUp ? from - 2 : from + 1] ?? null, ids);
    }
    return true;
  };

  /** The side of the row `id` the dragged account would land on. */
  const landingOn = (id: string): "above" | "below" | null => {
    if (!drag?.inside) return null;
    if (drag.above !== null) return drag.above === id ? "below" : null;
    return ids.find((one) => one !== drag.id) === id ? "above" : null;
  };

  return { rows, drag, landingOn, onHandlePress: isMovable ? start : null, moveByKey };
}
