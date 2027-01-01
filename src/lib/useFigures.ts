import { type DependencyList, useMemo, useSyncExternalStore } from "react";
import { displayLocale, subscribeToDisplayLocale } from "./displayLocale";

/**
 * NUM-002 — a `useMemo` for what holds written figures: made again when the display language
 * changes, which the figures' formatters read by themselves.
 */
export function useFigures<T>(make: () => T, deps: DependencyList): T {
  const language = useSyncExternalStore(subscribeToDisplayLocale, displayLocale);
  // biome-ignore lint/correctness/useExhaustiveDependencies: the caller's own, checked there
  return useMemo(make, [...deps, language]);
}
