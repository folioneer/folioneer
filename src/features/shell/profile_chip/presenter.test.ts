import { describe, expect, it } from "vitest";
import { chipProfileName, menuItemForKey } from "./presenter";

describe("profile chip presenter", () => {
  // PFL-011 — the default profile, unnamed, reads in the window's language.
  it("names the profile in use, the unnamed default in the window's language", () => {
    expect(chipProfileName({ id: "default-profile", name: null }, "Me")).toBe("Me");
    expect(chipProfileName({ id: "p-1", name: "Parent" }, "Me")).toBe("Parent");
    expect(chipProfileName(null, "Me")).toBe("Me");
  });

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
});
