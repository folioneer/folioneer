/** The `aria-describedby` of a field: what is to correct, then the hint its form gives it. */
export function describedBy(id: string, error?: string, hint?: string): string | undefined {
  return [error && `${id}-error`, hint].filter(Boolean).join(" ") || undefined;
}
