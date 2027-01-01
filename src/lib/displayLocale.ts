// The display language, set from the i18n config at start-up and on every change of language —
// tests may override via setDisplayLocale("en").
let current = "fr";
const listeners = new Set<() => void>();

export function setDisplayLocale(locale: string): void {
  current = locale;
  for (const onChange of listeners) onChange();
}

export function displayLocale(): string {
  return current;
}

/** Calls `onChange` at each change of the display language; the answer stops it. */
export function subscribeToDisplayLocale(onChange: () => void): () => void {
  listeners.add(onChange);
  return () => listeners.delete(onChange);
}
