import { GripVertical } from "lucide-react";
import type { RowDrag } from "./useRowDrag";

/** ACC-007 — the name of the account being dragged, beside the pointer. */
export function DraggedAccount({ drag, name }: { drag: RowDrag; name: string }) {
  return (
    <div
      id="account-dragged"
      aria-hidden="true"
      className="fixed z-50 flex items-center gap-2 rounded-lg bg-m3-surface-container-high px-3 py-2 text-sm font-medium text-m3-on-surface shadow-elevation-2 pointer-events-none"
      style={{ left: drag.x + 8, top: drag.y - 18 }}
    >
      <GripVertical size={16} className="text-m3-on-surface-variant" />
      {name}
    </div>
  );
}
