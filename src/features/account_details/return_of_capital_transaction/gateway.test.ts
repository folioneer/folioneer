import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockInvoke = vi.mocked(invoke);

// Imported after the mock is registered, so that the bindings pick it up.
const { returnOfCapitalGateway } = await import("./gateway");

describe("returnOfCapitalGateway (ROC-010, ROC-030)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("invokes record_return_of_capital with what the form sends", async () => {
    mockInvoke.mockResolvedValue(null);
    const dto = {
      account_id: "acc-1",
      asset_id: "a-ardent",
      date: "2026-05-12",
      amount_micros: 30_000_000,
      currency: "USD",
      exchange_rate: 1_000_000,
      note: null,
    };
    const result = await returnOfCapitalGateway.recordReturnOfCapital(dto);
    expect(mockInvoke).toHaveBeenCalledWith("record_return_of_capital", { dto });
    expect(result).toEqual({ status: "ok", data: null });
  });

  // FE-8 — the core's refusal comes back as it is, never thrown.
  it("invokes correct_return_of_capital and returns its refusal unchanged", async () => {
    mockInvoke.mockRejectedValue({ code: "ReturnOfCapitalBeforeHolding" });
    const dto = {
      account_id: "acc-1",
      transaction_id: "tx-roc-1",
      date: "2026-05-12",
      amount_micros: 30_000_000,
      currency: "USD",
      exchange_rate: 920_000,
      note: "corrected",
    };
    const result = await returnOfCapitalGateway.correctReturnOfCapital(dto);
    expect(mockInvoke).toHaveBeenCalledWith("correct_return_of_capital", { dto });
    expect(result).toEqual({ status: "error", error: { code: "ReturnOfCapitalBeforeHolding" } });
  });
});
