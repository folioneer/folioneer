import { todayIso } from "@/ui/format/date";
import { useAppStore } from "./store";

/**
 * DEM-017 — the day the core reads the figures at, `YYYY-MM-DD`: the demo's date while the demo
 * is open, else today. What a figure's age or current year is compared with, never the date of
 * an entry (`todayIso`).
 */
export function useToday(): string {
  return useAppStore((state) => (state.demo.open && state.demo.date) || todayIso());
}
