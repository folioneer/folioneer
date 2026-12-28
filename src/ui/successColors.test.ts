/// <reference types="node" />
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync("src/ui/global.css", "utf8");

const DARK_STARTS = css.indexOf("\n.dark {");
const THEMES = { light: css.slice(0, DARK_STARTS), dark: css.slice(DARK_STARTS) };

const token = (theme: string, name: string) => {
  const value = new RegExp(`--color-m3-${name}: (#[0-9a-f]{6});`).exec(theme)?.[1];
  if (!value) throw new Error(`no colour ${name}`);
  return value;
};

/** WCAG 2.1 — the relative luminance of a colour written `#rrggbb`. */
const luminance = (color: string) => {
  const [red = 0, green = 0, blue = 0] = [1, 3, 5].map((at) => {
    const share = Number.parseInt(color.slice(at, at + 2), 16) / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
};

const contrast = (one: string, other: string) => {
  const [dark = 0, light = 0] = [luminance(one), luminance(other)].sort((a, b) => a - b);
  return (light + 0.05) / (dark + 0.05);
};

// #1611 — a gain, money coming in and the button of what comes in are green, and readable.
describe.each(Object.entries(THEMES))("the green of the %s theme", (_, theme) => {
  it.each([
    "surface",
    "surface-container-lowest",
    "surface-container-low",
    "surface-container",
    "surface-container-high",
    "surface-container-highest",
  ])("reads on %s", (surface) => {
    expect(contrast(token(theme, "success"), token(theme, surface))).toBeGreaterThanOrEqual(4.5);
  });

  it("reads on its container, and is no gold", () => {
    expect(
      contrast(token(theme, "on-success-container"), token(theme, "success-container")),
    ).toBeGreaterThanOrEqual(4.5);
    expect(token(theme, "success")).not.toBe(token(theme, "tertiary"));
  });
});
