import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { checkPriceForm } from "./validatePriceForm";

const DATE = "2026-04-01";
const VALID = { isValid: true, priceError: null, dateError: null };
const NOT_YET = { isValid: false, priceError: null, dateError: null };

describe("checkPriceForm — the price", () => {
  it("accepts a positive number, and says what is wrong with any other", () => {
    const notPositive = {
      ...NOT_YET,
      priceError: { key: "price_modal.error_price_not_positive" },
    };
    expect(checkPriceForm("12.5", DATE)).toEqual(VALID);
    expect(checkPriceForm("0", DATE)).toEqual(notPositive);
    expect(checkPriceForm("-5", DATE)).toEqual(notPositive);
    expect(checkPriceForm("abc", DATE)).toEqual(notPositive);
  });

  it("says nothing of an empty price, which is not valid yet", () => {
    expect(checkPriceForm("", DATE)).toEqual(NOT_YET);
  });
});

describe("checkPriceForm — the date, just after local midnight", () => {
  // 00:30 in Paris on 9 October is still the 8th in UTC.
  beforeEach(() => {
    vi.stubEnv("TZ", "Europe/Paris");
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-10-08T22:30:00Z"));
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllEnvs();
  });

  it("accepts today as the user lives it and refuses tomorrow, a malformed date or a day that does not exist", () => {
    const refused = (key: string) => ({ ...NOT_YET, dateError: { key } });
    expect(checkPriceForm("10", "2026-10-09")).toEqual(VALID);
    expect(checkPriceForm("10", "2026-10-10")).toEqual(refused("price_modal.error_future_date"));
    expect(checkPriceForm("10", "09/10/2026")).toEqual(refused("price_modal.error_invalid_date"));
    expect(checkPriceForm("10", "2026-02-31")).toEqual(refused("price_modal.error_invalid_date"));
    expect(checkPriceForm("10", "")).toEqual(NOT_YET);
  });
});
