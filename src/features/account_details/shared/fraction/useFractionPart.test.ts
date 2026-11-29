import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { useFractionPart } from "./useFractionPart";

describe("useFractionPart (FRA-024)", () => {
  it("sends no fraction until one was sold, and none while a field is no figure", () => {
    const { result } = renderHook(() => useFractionPart("2026-06-15"));
    expect(result.current.dto).toBeNull();
    act(() => result.current.handleChange("sold", true));
    expect(result.current.dto).toBeUndefined();
    act(() => {
      result.current.handleChange("quantity", "0.4");
      result.current.handleChange("cash", "abc");
    });
    expect(result.current.dto).toBeUndefined();
    act(() => result.current.handleChange("cash", "18.2"));
    expect(result.current.dto).toEqual({ quantity: "0.4", cash: 18_200_000, date: null });
    // F32 — a figure out of bounds is sent: the core refuses it and says why.
    act(() => result.current.handleChange("quantity", "0"));
    expect(result.current.dto).toEqual({ quantity: "0", cash: 18_200_000, date: null });
  });

  it("is paid on the operation's date until another is typed", () => {
    const { result, rerender } = renderHook(({ date }) => useFractionPart(date), {
      initialProps: { date: "2026-06-15" },
    });
    expect(result.current.data.paidOn).toBe("2026-06-15");
    rerender({ date: "2026-06-16" });
    expect(result.current.data.paidOn).toBe("2026-06-16");
    act(() => {
      result.current.handleChange("sold", true);
      result.current.handleChange("quantity", "0.4");
      result.current.handleChange("cash", "18.2");
      result.current.handleChange("paidOn", "2026-06-19");
    });
    rerender({ date: "2026-06-17" });
    expect(result.current.data.paidOn).toBe("2026-06-19");
    expect(result.current.dto?.date).toBe("2026-06-19");
  });
});
