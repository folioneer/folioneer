import { describe, expect, it } from "vitest";
import type { AccountError } from "@/bindings";
import { splitMarkErrorToI18n } from "./presenter";

describe("splitMarkErrorToI18n (MKT-237)", () => {
  const said: AccountError[] = [
    { code: "SplitNotUnrecorded" },
    { code: "SplitNotMarked" },
    { code: "AccountNotFound", account_id: "acc-1" },
    { code: "InvalidDate" },
    { code: "DatabaseError" },
  ];

  it.each(said)("says $code in its own words", (error) => {
    expect(splitMarkErrorToI18n(error)).toEqual({ key: `error.${error.code}` });
  });

  it("says any other refusal as an unknown error", () => {
    expect(splitMarkErrorToI18n({ code: "ClosedPosition" })).toEqual({ key: "error.Unknown" });
  });
});
