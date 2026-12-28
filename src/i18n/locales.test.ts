import i18next from "i18next";
import { describe, expect, it } from "vitest";
import de from "./locales/de/common.json";
import en from "./locales/en/common.json";
import fr from "./locales/fr/common.json";

/**
 * Recursively collects every leaf key path under a non-empty object `obj`
 * (e.g. `account_performance.period_current_year`). An empty object at any level collects
 * nothing for that branch — this only walks objects that already exist, it
 * does not manufacture a fake leaf for a missing/undefined namespace.
 */
function collectKeyPaths(obj: Record<string, unknown>, prefix: string): string[] {
  return Object.entries(obj).flatMap(([key, value]) => {
    const path = prefix ? `${prefix}.${key}` : key;
    if (value !== null && typeof value === "object") {
      return collectKeyPaths(value as Record<string, unknown>, path);
    }
    return [path];
  });
}

// #390 — every language carries every key of the English one, and no other (i18n-rules.md).
describe("i18n locales — every key in every language", () => {
  const english = collectKeyPaths(en as Record<string, unknown>, "").sort();
  it.each([
    ["fr", fr],
    ["de", de],
  ])("%s has exactly the English keys", (_lang, locale) => {
    expect(collectKeyPaths(locale as Record<string, unknown>, "").sort()).toEqual(english);
  });

  // Every value keeps the placeholders and nested keys of its English one.
  it.each([
    ["fr", fr],
    ["de", de],
  ])("%s keeps every placeholder", (_lang, locale) => {
    const marks = (text: string) => (text.match(/\{\{\s*\w+\s*\}\}|\$t\([^)]*\)/g) ?? []).sort();
    const valueAt = (tree: unknown, path: string) =>
      path.split(".").reduce<unknown>((node, key) => (node as Record<string, unknown>)[key], tree);
    for (const path of english) {
      expect([path, marks(String(valueAt(locale, path)))]).toEqual([
        path,
        marks(String(valueAt(en, path))),
      ]);
    }
  });

  // The French word for an asset is « actif » in every text.
  it("fr never says « asset »", () => {
    const words = JSON.stringify(fr)
      .replace(/"[\w]+":/g, "")
      .replace(/\{\{\w+\}\}/g, "");
    expect(words).not.toMatch(/\bassets?\b/i);
  });

  // French and German write a decimal comma: a figure shown as an example has no dot.
  it.each([
    ["fr", fr],
    ["de", de],
  ])("%s writes a decimal comma in the figures its forms suggest", (_lang, locale) => {
    const suggested = english.filter((path) => path.endsWith("_placeholder"));
    expect(suggested.length).toBeGreaterThan(0);
    for (const path of suggested) {
      const text = path
        .split(".")
        .reduce<unknown>((node, key) => (node as Record<string, unknown>)[key], locale);
      expect([path, String(text)]).toEqual([path, expect.not.stringMatching(/\d\.\d/)]);
    }
  });

  it("German resolves its interpolations", async () => {
    const instance = i18next.createInstance();
    await instance.init({
      lng: "de",
      resources: { de: { translation: de } },
      interpolation: { escapeValue: false },
    });
    expect(instance.t("account_performance.period_current_year", { year: 2026 })).toBe(
      "2026 (YTD)",
    );
  });
});

// TODO-004 — the price-age and FX-rate-age labels on the holding row carry the age
// alone; the same day reads as zero days so every row lines up.
describe("i18n locales — staleness labels carry the age alone (TODO-004)", () => {
  it.each([
    ["en", en, "0d", "{{days}}d"],
    ["fr", fr, "0 j", "{{days}} j"],
  ])("%s: price and FX-rate age", (_lang, locale, today, daysAgo) => {
    expect(locale.mkt.staleness_today).toBe(today);
    expect(locale.mkt.staleness_days_ago).toBe(daysAgo);
    expect(locale.currency.rate_staleness_today).toBe(today);
    expect(locale.currency.rate_staleness_days_old).toBe(daysAgo);
  });
});

// PRF-036 / PRF-044 — the gain column and the current year's row, in every language.
describe("i18n locales — the performance table names its gain and its running year", () => {
  it.each([
    ["en", en, "Gain for the period"],
    ["fr", fr, "Gain de la période"],
  ])("%s", async (lng, resources, gainColumn) => {
    const instance = i18next.createInstance();
    await instance.init({
      lng,
      resources: { [lng]: { translation: resources } },
      interpolation: { escapeValue: false },
    });

    expect(instance.t("account_performance.column_period_over_period")).toBe(gainColumn);
    expect(instance.t("account_performance.period_current_year", { year: 2026 })).toBe(
      "2026 (YTD)",
    );
  });
});

function collectValues(obj: Record<string, unknown>): string[] {
  return Object.values(obj).flatMap((value) =>
    value !== null && typeof value === "object"
      ? collectValues(value as Record<string, unknown>)
      : [String(value)],
  );
}

// #673 — a reader may picture a person behind "agent": every string says "AI agent" /
// "agent IA" (the `{{agent}}` placeholder is the program's own name, not the word).
describe("i18n locales — an agent is always an AI agent", () => {
  it("never says agent alone in English", () => {
    const bare = collectValues(en)
      .map((text) => text.replaceAll("{{agent}}", ""))
      .filter((text) => /(?<!AI )\bagents?\b/i.test(text));
    expect(bare).toEqual([]);
  });

  it("never says agent alone in French", () => {
    const bare = collectValues(fr)
      .map((text) => text.replaceAll("{{agent}}", ""))
      .filter((text) => /\bagents?\b(?! IA)/i.test(text));
    expect(bare).toEqual([]);
  });
});
