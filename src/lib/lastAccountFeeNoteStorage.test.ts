import { afterEach, describe, expect, it } from "vitest";
import { getLastAccountFeeNote, setLastAccountFeeNote } from "./lastAccountFeeNoteStorage";

describe("lastAccountFeeNoteStorage", () => {
  afterEach(() => localStorage.clear());

  it("keeps the last note of each account", () => {
    setLastAccountFeeNote("acc-1", "Custody fees");
    setLastAccountFeeNote("acc-2", "Account keeping");
    expect(getLastAccountFeeNote("acc-1")).toBe("Custody fees");
    expect(getLastAccountFeeNote("acc-2")).toBe("Account keeping");
  });

  it("offers none once a fee was recorded without a note", () => {
    setLastAccountFeeNote("acc-1", "Custody fees");
    setLastAccountFeeNote("acc-1", " ");
    expect(getLastAccountFeeNote("acc-1")).toBe("");
  });
});
