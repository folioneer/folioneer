import type { ReactNode } from "react";

/** #1125 (the validated mock) — the page of a blocked start: one column, its title first. */
export function BlockedStartLayout({ title, children }: { title: string; children: ReactNode }) {
  return (
    <main className="h-screen overflow-y-auto flex bg-m3-surface p-8">
      <div className="max-w-xl w-full m-auto flex flex-col gap-5">
        <h1 id="blocked-start-title" className="text-xl font-medium text-m3-on-surface">
          {title}
        </h1>
        {children}
      </div>
    </main>
  );
}

/** One paragraph of it. */
export function StartText({ id, children }: { id?: string; children: ReactNode }) {
  return (
    <p id={id} className="text-sm leading-relaxed text-m3-on-surface-variant">
      {children}
    </p>
  );
}
