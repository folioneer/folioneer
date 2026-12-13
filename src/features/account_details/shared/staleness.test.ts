import { describe, expect, it } from "vitest";
import { formatFxStaleness, formatStaleness } from "./staleness";

describe("formatStaleness", () => {
  const today = new Date("2026-05-17");

  // MKT-140 — no date → null (caller renders no label)
  it("returns null when currentPriceDate is null", () => {
    expect(formatStaleness(null, today)).toBeNull();
  });

  // MKT-140 — same day → today i18n key
  it("returns the today i18n key when currentPriceDate equals today", () => {
    expect(formatStaleness("2026-05-17", today)).toEqual({ key: "mkt.staleness_today" });
  });

  // MKT-140 — one day ago → days_ago i18n key with days=1
  it("returns the days_ago i18n key with days=1 when currentPriceDate is one day before today", () => {
    expect(formatStaleness("2026-05-16", today)).toEqual({
      key: "mkt.staleness_days_ago",
      params: { days: 1 },
    });
  });

  // MKT-140 — multiple days ago → days_ago i18n key with days=N
  it("returns the days_ago i18n key with days=7 when currentPriceDate is seven days before today", () => {
    expect(formatStaleness("2026-05-10", today)).toEqual({
      key: "mkt.staleness_days_ago",
      params: { days: 7 },
    });
  });

  // MKT-140 — large delta (e.g. stale data after holiday)
  it("returns the days_ago i18n key with days=30 when currentPriceDate is thirty days before today", () => {
    expect(formatStaleness("2026-04-17", today)).toEqual({
      key: "mkt.staleness_days_ago",
      params: { days: 30 },
    });
  });
});

describe("formatFxStaleness", () => {
  const today = new Date("2026-05-17");

  // FXR-090 — no FX rate date → null (no staleness label shown)
  it("returns null when fxRateDate is null", () => {
    expect(formatFxStaleness(null, today)).toBeNull();
  });

  // FXR-090 — rate dated today → the currency "today" key
  it("returns the rate_staleness_today key when the rate is from today", () => {
    expect(formatFxStaleness("2026-05-17", today)).toEqual({
      key: "currency.rate_staleness_today",
    });
  });

  // FXR-090 — older rate → the days_old key with the day delta
  it("returns the rate_staleness_days_old key with days=4 when the rate is four days old", () => {
    expect(formatFxStaleness("2026-05-13", today)).toEqual({
      key: "currency.rate_staleness_days_old",
      params: { days: 4 },
    });
  });

  // FXR-090 — unparseable date → null
  it("returns null when fxRateDate is not a valid date", () => {
    expect(formatFxStaleness("not-a-date", today)).toBeNull();
  });
});
