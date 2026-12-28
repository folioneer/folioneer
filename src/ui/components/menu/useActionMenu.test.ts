import { describe, expect, it } from "vitest";
import { menuItemForKey, menuTop } from "./useActionMenu";

describe("a menu's keys and place", () => {
  // #805 — the keys of an ARIA menu, wrapping at both ends; with nothing focused Down
  // reaches the first item and Up the last.
  it("finds the menu item a key moves to", () => {
    expect(menuItemForKey("ArrowDown", 0, 3)).toBe(1);
    expect(menuItemForKey("ArrowDown", 2, 3)).toBe(0);
    expect(menuItemForKey("ArrowUp", 0, 3)).toBe(2);
    expect(menuItemForKey("ArrowUp", 2, 3)).toBe(1);
    expect(menuItemForKey("ArrowDown", -1, 3)).toBe(0);
    expect(menuItemForKey("ArrowUp", -1, 3)).toBe(2);
    expect(menuItemForKey("Home", 2, 3)).toBe(0);
    expect(menuItemForKey("End", 0, 3)).toBe(2);
    expect(menuItemForKey("Tab", 0, 3)).toBeNull();
    expect(menuItemForKey("ArrowDown", -1, 0)).toBeNull();
  });

  // #1528 — near the window's end the menu goes up, never above its top.
  it("sits under its button, or higher where the window ends", () => {
    expect(menuTop(100, 200, 800)).toBe(104);
    expect(menuTop(700, 200, 800)).toBe(592);
    expect(menuTop(700, 900, 800)).toBe(8);
  });
});
