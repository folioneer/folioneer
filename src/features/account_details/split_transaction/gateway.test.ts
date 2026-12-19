import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockInvoke = vi.mocked(invoke);

// Import after mock is registered so bindings.ts picks up the mock
const { splitGateway } = await import("./gateway");

describe("splitGateway — split marks (MKT-235, MKT-236)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("invokes add_split_mark with the account, the asset and the split's date", async () => {
    mockInvoke.mockResolvedValue(null);
    const result = await splitGateway.addSplitMark("account-1", "asset-1", "2026-06-12");
    expect(mockInvoke).toHaveBeenCalledWith("add_split_mark", {
      accountId: "account-1",
      assetId: "asset-1",
      date: "2026-06-12",
    });
    expect(result).toEqual({ status: "ok", data: null });
  });

  it("invokes remove_split_mark with the account, the asset and the split's date", async () => {
    mockInvoke.mockResolvedValue(null);
    const result = await splitGateway.removeSplitMark("account-1", "asset-1", "2026-06-12");
    expect(mockInvoke).toHaveBeenCalledWith("remove_split_mark", {
      accountId: "account-1",
      assetId: "asset-1",
      date: "2026-06-12",
    });
    expect(result).toEqual({ status: "ok", data: null });
  });

  it("returns each refusal as the backend gives it (MKT-237)", async () => {
    mockInvoke.mockRejectedValueOnce({ code: "SplitNotUnrecorded" });
    expect(await splitGateway.addSplitMark("account-1", "asset-1", "2026-06-12")).toEqual({
      status: "error",
      error: { code: "SplitNotUnrecorded" },
    });
    mockInvoke.mockRejectedValueOnce({ code: "SplitNotMarked" });
    expect(await splitGateway.removeSplitMark("account-1", "asset-1", "2026-06-12")).toEqual({
      status: "error",
      error: { code: "SplitNotMarked" },
    });
  });
});
