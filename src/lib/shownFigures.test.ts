import { beforeEach, describe, expect, it } from "vitest";
import { setDisplayLocale } from "./displayLocale";
import {
  exactWhenCut,
  formatAmount,
  formatExactFigure,
  formatExactQuantity,
  formatFactor,
  formatFeeRate,
  formatPrice,
  formatQuantity,
  formatRate,
} from "./shownFigures";

beforeEach(() => {
  setDisplayLocale("en");
});

describe("the decimals of a figure only shown (NUM-014)", () => {
  it.each([
    ["20", "20"],
    ["0.125", "0.125"],
    ["1250000", "1,250,000"],
    ["3.1415", "3.1415"],
    ["0.0001", "0.0001"],
    ["0.000012", "0.000012"],
    ["0.00000001", "0.00000001"],
  ])("writes the quantity %s whole, with no useless zero", (quantity, shown) => {
    expect(formatQuantity(quantity)).toBe(shown);
    expect(exactWhenCut(quantity)).toBeNull();
  });

  it.each([
    ["0.01234567", "0.0123…", "0.01234567"],
    ["1.99999", "1.9999…", "1.99999"],
    ["5.00000001", "5…", "5.00000001"],
    ["0.00001234", "0.000012…", "0.00001234"],
    ["90000000.00000001", "90,000,000…", "90,000,000.00000001"],
  ])(
    "cuts the quantity %s, never rounding it, and keeps it whole apart",
    (quantity, cut, exact) => {
      expect(formatQuantity(quantity)).toBe(cut);
      expect(exactWhenCut(quantity)).toBe(exact);
    },
  );

  it("writes an amount with two decimals, rounded", () => {
    expect(formatAmount(1_234_567_000)).toBe("1,234.57");
    expect(formatAmount(20_000_000)).toBe("20.00");
  });

  it.each([
    [112_456_700, "112.46"],
    [10_000_000, "10.00"],
    [9_999_900, "9.9999"],
    [4_500_000, "4.50"],
    [7_485_350, "7.4854"],
    [10_000, "0.01"],
    [9_900, "0.0099"],
    [12, "0.000012"],
  ])("writes a price of %i millionths as %s", (micros, shown) => {
    expect(formatPrice(micros)).toBe(shown);
  });

  it.each([
    [1_000_000, "1.00"],
    [936_600, "0.9366"],
    [160_123_456, "160.1235"],
    [25_000_000_000, "25,000.00"],
    [6_250, "0.00625"],
  ])("writes a rate of %i millionths as %s", (micros, shown) => {
    expect(formatRate(micros)).toBe(shown);
  });

  it("follows the display language", () => {
    setDisplayLocale("fr");
    expect(formatQuantity("0.01234567")).toBe("0,0123…");
    expect(exactWhenCut("0.01234567")).toBe("0,01234567");
    expect(formatQuantity("20")).toBe("20");
    expect(formatAmount(1_234_500_000)).toBe("1\u202f234,50");
    expect(formatPrice(7_485_300)).toBe("7,4853");
    expect(formatRate(936_600)).toBe("0,9366");
  });
});

describe("the figures to copy or to approve (NUM-015)", () => {
  it("keeps every decimal of a quantity, past what a number holds", () => {
    expect(formatExactQuantity("20")).toBe("20");
    expect(formatExactQuantity("90000000.00000001")).toBe("90,000,000.00000001");
  });

  it("keeps every decimal of any other figure, and at least two", () => {
    expect(formatExactFigure(45_000_000)).toBe("45.00");
    expect(formatExactFigure(50_125_001)).toBe("50.125001");
  });
});

describe("a split's factor (SPL-060)", () => {
  it("is trimmed", () => {
    expect(formatFactor(20_000_000)).toBe("20");
    expect(formatFactor(1_500_000)).toBe("1.5");
  });
});

describe("a yearly fee's percentage", () => {
  it("cuts a rate at four decimals, never rounding it up", () => {
    expect(formatFeeRate(66_666)).toBe("0.0666");
    expect(formatFeeRate(83_333)).toBe("0.0833");
    expect(formatFeeRate(999_999)).toBe("0.9999");
  });

  it("writes a rate with four decimals at most, trimmed", () => {
    expect(formatFeeRate(62_500)).toBe("0.0625");
    expect(formatFeeRate(5_208)).toBe("0.0052");
    expect(formatFeeRate(200_000)).toBe("0.2");
    expect(formatFeeRate(1_000_000)).toBe("1");
  });

  it("keeps every decimal of a rate that would read as zero", () => {
    expect(formatFeeRate(83)).toBe("0.000083");
    expect(formatFeeRate(1)).toBe("0.000001");
  });

  it("follows the display language", () => {
    setDisplayLocale("fr");
    expect(formatFeeRate(62_500)).toBe("0,0625");
  });
});
