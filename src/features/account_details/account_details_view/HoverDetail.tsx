import type { ReactNode } from "react";

interface HoverDetailProps {
  id: string;
  /** Already translated; nothing to say leaves the figure alone. */
  detail: string | false | null | undefined;
  children: ReactNode;
}

/** #1528 (the validated mock) — a figure whose detail is read on hover, and by a screen reader. */
export function HoverDetail({ id, detail, children }: HoverDetailProps) {
  if (!detail) return children;
  return (
    <span title={detail}>
      {children}
      <span id={id} className="sr-only">
        {detail}
      </span>
    </span>
  );
}
