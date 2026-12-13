import { renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { todayIso } from "@/ui/format/date";
import { useAppStore } from "./store";
import { useToday } from "./useToday";

describe("useToday", () => {
  afterEach(() => {
    useAppStore.setState({ demo: { available: false, open: false } });
  });

  // DEM-017 (#1043) — today is the demo's date while it is open, else this computer's.
  it.each([
    [true, "2020-06-30"],
    [false, todayIso()],
  ])("the demo open: %s, today is %s", (open, today) => {
    useAppStore.setState({ demo: { available: true, open, date: "2020-06-30" } });
    expect(renderHook(() => useToday()).result.current).toBe(today);
  });
});
