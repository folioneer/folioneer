import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import i18n from "@/i18n/config";
import { AtCostMark } from "./AtCostMark";
import { AtCostNote } from "./AtCostNote";

const rows = (...atCost: string[][]) => atCost.map((names) => ({ atCost: names }));
const note = () => screen.queryByRole("note")?.textContent;

describe("the holdings counted at their cost", () => {
  afterEach(() => i18n.changeLanguage("en"));

  // PRF-S13
  it("#1601 says once which holding had no price", () => {
    render(<AtCostNote rows={rows(["Beta Fund"], ["Beta Fund"])} idPrefix="x" />);
    expect(note()).toBe(
      "Beta Fund had no price at the end of some periods: it is counted there at its cost, so its gain or loss does not show.",
    );
  });

  // PRF-028
  it("#1601 names every holding of the periods shown, each once, in the order of names", () => {
    render(<AtCostNote rows={rows(["Zephyr"], ["Éclair", "Zephyr"])} idPrefix="x" />);
    expect(note()).toMatch(/^Éclair and Zephyr had no price .* they are counted/);
  });

  it("#1601 says nothing when each holding has a price", () => {
    render(
      <>
        <AtCostNote rows={rows([], [])} idPrefix="x" />
        <AtCostMark names={[]} id="mark" />
      </>,
    );
    expect(note()).toBeUndefined();
    expect(document.querySelector("#mark")).toBeNull();
  });

  it.each([
    ["en", "Beta Fund is counted at its cost"],
    ["fr", "Beta Fund : compté à son coût"],
    ["de", "Beta Fund wird zum Einstand gezählt"],
  ])("#1601 names it on the period's mark (%s)", async (language, text) => {
    await i18n.changeLanguage(language);
    render(<AtCostMark names={["Beta Fund"]} id="mark" />);
    expect(screen.getByTitle(text)).toHaveTextContent(text);
  });
});
