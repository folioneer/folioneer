import { describe, expect, it } from "vitest";
import type { Account, Asset } from "@/bindings";
import { presentAccountScopeOptions, presentAssetCatalogOptions } from "./globalPresenter";

describe("globalPresenter", () => {
  // #1074 (F34) — the account scopes by name, case and accents ignored.
  it("offers the accounts by name", () => {
    const accounts = [
      { id: "a-wallet", name: "Wallet" },
      { id: "a-epargne", name: "épargne" },
    ] as Account[];
    expect(presentAccountScopeOptions(accounts, "fr").map((o) => o.accountId)).toEqual([
      "a-epargne",
      "a-wallet",
    ]);
  });

  // PRF-082, #1074 (F34) — the active non-cash assets of the catalog, by name.
  it("offers the active non-cash assets by name", () => {
    const assets = [
      { id: "s-zebre", name: "zèbre", is_archived: false },
      { id: "s-old", name: "Ancien", is_archived: true },
      { id: "s-elephant", name: "Éléphant", is_archived: false },
    ] as Asset[];
    expect(presentAssetCatalogOptions(assets, "fr").map((o) => o.assetId)).toEqual([
      "s-elephant",
      "s-zebre",
    ]);
  });
});
