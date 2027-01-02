import type React from "react";

interface ContentProps {
  children: React.ReactNode;
}

/** Positioned: a hidden text (`sr-only`) in a table scrolled sideways is clipped here, not by the page. */
export function Content({ children }: ContentProps) {
  return <main className="relative flex-1 overflow-hidden flex flex-col">{children}</main>;
}
