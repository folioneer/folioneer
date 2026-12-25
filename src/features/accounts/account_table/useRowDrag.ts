import {
  type PointerEvent,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

/** A row being dragged by its handle, and where a drop would put it. */
export interface RowDrag {
  id: string;
  x: number;
  y: number;
  /** The row just above the drop; null puts it first. */
  above: string | null;
  /** The pointer is over the rows: a drop there moves the row, elsewhere it changes nothing. */
  inside: boolean;
}

interface Row {
  id: string;
  top: number;
  bottom: number;
  left: number;
  right: number;
}

/** How far the pointer moves before a press on a handle becomes a drag. */
const THRESHOLD = 4;

function dropPlace(rows: Row[], x: number, y: number): Pick<RowDrag, "above" | "inside"> {
  const [first, last] = [rows[0], rows[rows.length - 1]];
  if (!first || !last) return { above: null, inside: false };
  const half = (first.bottom - first.top) / 2;
  const inside =
    x >= first.left && x <= first.right && y >= first.top - half && y <= last.bottom + half;
  const over = rows.filter((row) => (row.top + row.bottom) / 2 < y);
  return { above: over[over.length - 1]?.id ?? null, inside };
}

/** The click that ends a drag opens nothing: it is taken before any row hears it. */
function ignoreNextClick() {
  const ignore = (event: globalThis.MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
  };
  window.addEventListener("click", ignore, true);
  setTimeout(() => window.removeEventListener("click", ignore, true));
}

/**
 * Drags a row of `container` by its handle, with the pointer; the rows carry `data-drag-id`. A
 * press becomes a drag once the pointer moves. Escape cancels it, as does a pointer the window
 * loses; no other key acts meanwhile.
 */
export function useRowDrag(
  container: RefObject<HTMLElement | null>,
  onDrop: (id: string, above: string | null) => void,
) {
  const [press, setPress] = useState<{ id: string; x: number; y: number } | null>(null);
  const [drag, setDrag] = useState<RowDrag | null>(null);
  // The latest drop handler: a render during the drag never restarts it.
  const dropped = useRef(onDrop);
  useLayoutEffect(() => {
    dropped.current = onDrop;
  });

  const start = useCallback((id: string, event: PointerEvent<HTMLElement>) => {
    if (event.button !== 0) return;
    setPress({ id, x: event.clientX, y: event.clientY });
  }, []);

  useEffect(() => {
    if (press === null) return;
    let isDragging = false;
    const placeAt = (event: globalThis.PointerEvent) => {
      const rows = container.current?.querySelectorAll<HTMLElement>("[data-drag-id]") ?? [];
      const others = Array.from(rows)
        .filter((row) => row.dataset.dragId !== press.id)
        .map((row) => {
          const { top, bottom, left, right } = row.getBoundingClientRect();
          return { id: row.dataset.dragId ?? "", top, bottom, left, right };
        });
      return dropPlace(others, event.clientX, event.clientY);
    };
    const end = () => {
      setPress(null);
      setDrag(null);
    };
    const move = (event: globalThis.PointerEvent) => {
      const { clientX: x, clientY: y } = event;
      const moved = (x - press.x) ** 2 + (y - press.y) ** 2;
      if (!isDragging && moved < THRESHOLD ** 2) return;
      isDragging = true;
      setDrag({ id: press.id, x, y, ...placeAt(event) });
    };
    const up = (event: globalThis.PointerEvent) => {
      end();
      if (!isDragging) return;
      ignoreNextClick();
      const { above, inside } = placeAt(event);
      if (inside) dropped.current(press.id, above);
    };
    const key = (event: KeyboardEvent) => {
      if (!isDragging && event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      if (event.key !== "Escape") return;
      // The button is still held: its release is no click on a row either.
      if (isDragging) window.addEventListener("pointerup", ignoreNextClick, { once: true });
      end();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", end);
    window.addEventListener("blur", end);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", end);
      window.removeEventListener("blur", end);
      window.removeEventListener("keydown", key, true);
    };
  }, [press, container]);

  return { drag, start };
}
