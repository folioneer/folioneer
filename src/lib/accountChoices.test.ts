import { describe, expect, it } from "vitest";
import {
  destinationsOfTransfer,
  isArchivedAccount,
  openAccounts,
  otherAccounts,
} from "./accountChoices";

describe("otherAccounts (TRF-050, TRF-051)", () => {
  it("lists the portfolio's accounts but the one named", () => {
    const accounts = [{ id: "a" }, { id: "b" }, { id: "c" }] as never;
    expect(otherAccounts(accounts, "b").map((a) => a.id)).toEqual(["a", "c"]);
    expect(otherAccounts([{ id: "a" }] as never, "a")).toEqual([]);
  });

  // ACC-061 — nothing is offered to an archived account.
  it("leaves an archived account out", () => {
    const accounts = [{ id: "a" }, { id: "b", archived: true }, { id: "c" }] as never;
    expect(otherAccounts(accounts, "a").map((a) => a.id)).toEqual(["c"]);
    expect(openAccounts(accounts).map((a) => a.id)).toEqual(["a", "c"]);
    expect(isArchivedAccount(accounts, "b")).toBe(true);
    expect(isArchivedAccount(accounts, "a")).toBe(false);
    expect(isArchivedAccount(accounts, "gone")).toBe(false);
  });

  // ACC-061A — the correction shows where the transfer went, archived or not.
  it("keeps the archived account a transfer went to among its destinations", () => {
    const accounts = [
      { id: "a" },
      { id: "b", archived: true },
      { id: "c", archived: true },
      { id: "d" },
    ] as never;
    const ids = destinationsOfTransfer(accounts, { from_account_id: "a", to_account_id: "b" });
    expect(ids.map((a) => a.id)).toEqual(["b", "d"]);
  });
});
