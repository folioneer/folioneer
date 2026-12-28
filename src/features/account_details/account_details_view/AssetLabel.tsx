import type { ReactNode } from "react";

interface AssetLabelProps {
  name: string;
  reference: string;
  /** What the asset has to say, after its code. */
  children?: ReactNode;
}

/** #1528 (the validated mock) — an asset on one line: its name, cut when long and read whole on
 * hover, then its code. */
export function AssetLabel({ name, reference, children }: AssetLabelProps) {
  return (
    <div className="flex w-[250px] items-center gap-2">
      <span title={name} className="truncate font-medium text-m3-on-surface">
        {name}
      </span>
      <span className="shrink-0 text-xs text-m3-on-surface-variant">{reference}</span>
      {children}
    </div>
  );
}
