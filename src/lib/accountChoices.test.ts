import { describe, expect, it } from "vitest";
import { otherAccounts } from "./accountChoices";

describe("otherAccounts (TRF-050, TRF-051)", () => {
  it("lists the portfolio's accounts but the one named", () => {
    const accounts = [{ id: "a" }, { id: "b" }, { id: "c" }] as never;
    expect(otherAccounts(accounts, "b").map((a) => a.id)).toEqual(["a", "c"]);
    expect(otherAccounts([{ id: "a" }] as never, "a")).toEqual([]);
  });
});
