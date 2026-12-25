import { afterEach, describe, expect, it } from "vitest";
import { getAccountOrder, setAccountOrder } from "./accountOrderStorage";

describe("accountOrderStorage", () => {
  afterEach(() => {
    localStorage.clear();
  });

  it("holds one order for each profile, none until one is given", () => {
    setAccountOrder("mine", ["b", "a"]);
    expect(getAccountOrder("mine")).toEqual(["b", "a"]);
    expect(getAccountOrder("parent")).toEqual([]);
  });

  it.each(["not json", '{"a":1}', "null"])("reads %s as no order", (stored) => {
    localStorage.setItem("account_order_mine", stored);
    expect(getAccountOrder("mine")).toEqual([]);
  });
});
