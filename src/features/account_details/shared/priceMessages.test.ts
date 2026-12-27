import { describe, expect, it } from "vitest";
import {
  assetPriceMutationErrorToI18n,
  priceHistoryBackfillErrorToI18n,
  priceHistoryBackfillOutcomeToMessage,
  priceRefreshBlockedErrorToI18n,
} from "./priceMessages";

// F27 layer-3 presenter — variant coverage across the AssetError price surface.
// One payload-bearing variant (`InvalidDateFormat { date }`) gets interpolation;
// the rest fall through to the flat error key.
describe("assetPriceMutationErrorToI18n", () => {
  it("InvalidDateFormat interpolates the offending date payload", () => {
    expect(
      assetPriceMutationErrorToI18n({ code: "InvalidDateFormat", date: "2024/13/45" }),
    ).toEqual({
      key: "error.InvalidDateFormat",
      vars: { date: "2024/13/45" },
    });
  });

  it("AssetNotFound (carries id payload) maps to its flat key", () => {
    expect(assetPriceMutationErrorToI18n({ code: "AssetNotFound", id: "asset-1" })).toEqual({
      key: "error.AssetNotFound",
    });
  });

  it("PriceNotFound (carries asset_id + date payload) maps to its flat key", () => {
    expect(
      assetPriceMutationErrorToI18n({
        code: "PriceNotFound",
        asset_id: "asset-1",
        date: "2024-01-15",
      }),
    ).toEqual({ key: "error.PriceNotFound" });
  });

  it.each([
    "DatabaseError",
    "NotPositive",
    "PriceOutOfRange",
    "NonFinite",
    "DateInFuture",
  ] as const)("%s unit variant maps to its flat error key", (code) => {
    expect(assetPriceMutationErrorToI18n({ code })).toEqual({ key: `error.${code}` });
  });
});

// MKT-156 — F27 presenter for the price-refresh lock commands' error surface
describe("priceRefreshBlockedErrorToI18n", () => {
  it("AssetNotFound (carries id payload) maps to its flat key", () => {
    expect(priceRefreshBlockedErrorToI18n({ code: "AssetNotFound", id: "asset-1" })).toEqual({
      key: "error.AssetNotFound",
    });
  });

  it.each(["CashAssetNotEditable", "DatabaseError"] as const)(
    "%s unit variant maps to its flat error key",
    (code) => {
      expect(priceRefreshBlockedErrorToI18n({ code })).toEqual({ key: `error.${code}` });
    },
  );
});

// MKT-197 — the backfill outcome and its rejections, as snackbar messages.
describe("priceHistoryBackfillOutcomeToMessage (MKT-197)", () => {
  it("states both counts as a success when at least one close was written", () => {
    expect(priceHistoryBackfillOutcomeToMessage({ written: 12, already_priced: 3 })).toEqual({
      key: "mkt.backfill.success",
      vars: { written: 12, already_priced: 3 },
      variant: "success",
    });
  });

  it("states that nothing was left to fill as information when no close was written", () => {
    expect(priceHistoryBackfillOutcomeToMessage({ written: 0, already_priced: 40 })).toEqual({
      key: "mkt.backfill.nothing_missing",
      variant: "info",
    });
  });
});

describe("priceHistoryBackfillErrorToI18n (MKT-196)", () => {
  it.each([
    "AssetNeverHeld",
    "PriceRefreshBlocked",
    "TickerNotResolved",
    "ProviderUnreachable",
  ] as const)("%s maps to its backfill-specific key", (code) => {
    expect(priceHistoryBackfillErrorToI18n({ code })).toEqual({
      key: `mkt.backfill.error.${code}`,
    });
  });

  // MKT-210 — with no External provider chosen.
  it("NoExternalProvider maps to its flat key", () => {
    expect(priceHistoryBackfillErrorToI18n({ code: "NoExternalProvider" })).toEqual({
      key: "error.NoExternalProvider",
    });
  });

  it("AccountNotFound (carries account_id payload) maps to its flat key", () => {
    expect(
      priceHistoryBackfillErrorToI18n({ code: "AccountNotFound", account_id: "acc-1" }),
    ).toEqual({ key: "error.AccountNotFound" });
  });

  it("AssetNotFound (carries id payload) maps to its flat key", () => {
    expect(priceHistoryBackfillErrorToI18n({ code: "AssetNotFound", id: "asset-1" })).toEqual({
      key: "error.AssetNotFound",
    });
  });

  it.each(["CashAssetNotEditable", "Archived", "DatabaseError"] as const)(
    "%s maps to its flat error key",
    (code) => {
      expect(priceHistoryBackfillErrorToI18n({ code })).toEqual({ key: `error.${code}` });
    },
  );
});
