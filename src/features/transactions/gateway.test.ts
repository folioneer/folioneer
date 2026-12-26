import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, expectTypeOf, it, vi } from "vitest";
import type {
  AccountError,
  AssetError,
  BuyHoldingDTO,
  CorrectTransactionDTO,
  Event,
  SellHoldingDTO,
  Transaction,
  TransactionDraft,
} from "@/bindings";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockInvoke = vi.mocked(invoke);
const { transactionGateway } = await import("./gateway");

describe("transactionGateway — subscribeToEvents (DEBT-011)", () => {
  it("passes the callback the generated event discriminant, not a bare string", () => {
    expectTypeOf(transactionGateway.subscribeToEvents)
      .parameter(0)
      .parameter(0)
      .toEqualTypeOf<Event["type"]>();
  });
});

const makeTx = (): Transaction => ({
  id: "tx-1",
  account_id: "acc-1",
  asset_id: "asset-1",
  transaction_type: "Purchase",
  date: "2024-01-15",
  quantity: "1",
  unit_price: 100_000_000,
  exchange_rate: 1_000_000,
  fees: 0,
  total_amount: 100_000_000,
  note: null,
  realized_pnl: null,
  created_at: "2024-01-15T10:00:00Z",
  write_off_reason: null,
  transfer_id: null,
  added_deposit: false,
  split_factor: null,
  dividend_amount: null,
  dividend_currency: null,
  share_exchange_id: null,
  value_received: null,
  spin_off_percentage: null,
  operation_group_id: null,
  received_amount: null,
  received_currency: null,
});

const buyDto: BuyHoldingDTO = {
  account_id: "acc-1",
  asset_id: "asset-1",
  date: "2024-01-15",
  quantity: "1",
  unit_price: 100_000_000,
  exchange_rate: 1_000_000,
  fees: 0,
  total_amount: null,
  note: null,
};

describe("transactionGateway", () => {
  beforeEach(() => vi.clearAllMocks());

  // ── getAccountJournal (TXL-060) / getNonCashAssets (TRX-064) ─────────────────

  it("getAccountJournal sends the account and filter and returns the journal", async () => {
    const filter = {
      asset_id: "ast-1",
      transaction_type: null,
      amount_min: null,
      amount_max: 5_000_000,
      newest_first: true,
    };
    const journal = { rows: [], asset_ids: [], transaction_types: [], has_transactions: false };
    mockInvoke.mockResolvedValue(journal);
    expect(await transactionGateway.getAccountJournal("acc-1", filter)).toEqual({
      status: "ok",
      data: journal,
    });
    expect(mockInvoke).toHaveBeenCalledWith("get_account_journal", {
      accountId: "acc-1",
      filter,
    });
  });

  it("getNonCashAssets returns the core's list", async () => {
    mockInvoke.mockResolvedValue([]);
    expect(await transactionGateway.getNonCashAssets()).toEqual({ status: "ok", data: [] });
    expect(mockInvoke).toHaveBeenCalledWith("get_non_cash_assets");
  });

  // ── validateTransactionDraft (TRX-062) ──────────────────────────────────────

  it("validateTransactionDraft sends the draft and returns the check's answer", async () => {
    const draft: TransactionDraft = {
      kind: "Sell",
      account_id: "acc-1",
      asset_id: "ast-1",
      date: "2026-01-02",
      quantity: "2",
      entered: { mode: "Total", total: 95_000_000, exchange_rate: 1_000_000, fees: 5_000_000 },
      correcting: null,
    };
    mockInvoke.mockResolvedValue({ unit_price: 50_000_000, total_amount: 95_000_000 });
    const result = await transactionGateway.validateTransactionDraft(draft);
    expect(result).toEqual({
      status: "ok",
      data: { unit_price: 50_000_000, total_amount: 95_000_000 },
    });
    expect(mockInvoke).toHaveBeenCalledWith("validate_transaction_draft", { draft });

    mockInvoke.mockRejectedValue({
      code: "Oversell",
      available: "0.000001",
      requested: "0.000002",
    });
    expect(await transactionGateway.validateTransactionDraft(draft)).toEqual({
      status: "error",
      error: { code: "Oversell", available: "0.000001", requested: "0.000002" },
    });
  });

  // ── validateOpeningBalanceDraft (TRX-066) ───────────────────────────────────

  it("validateOpeningBalanceDraft sends the draft and returns the check's answer", async () => {
    const draft = {
      account_id: "acc-1",
      asset_id: "ast-1",
      date: "2026-01-02",
      quantity: "2",
      total_cost: null,
      exchange_rate: null,
    };
    mockInvoke.mockResolvedValue({ zero_cost: false });
    expect(await transactionGateway.validateOpeningBalanceDraft(draft)).toEqual({
      status: "ok",
      data: { zero_cost: false },
    });
    expect(mockInvoke).toHaveBeenCalledWith("validate_opening_balance_draft", { draft });

    mockInvoke.mockRejectedValue({ code: "TotalCostMissing" });
    expect(await transactionGateway.validateOpeningBalanceDraft(draft)).toEqual({
      status: "error",
      error: { code: "TotalCostMissing" },
    });
  });

  // ── buyHolding ──────────────────────────────────────────────────────────────

  it("buyHolding returns Transaction on success", async () => {
    const tx = makeTx();
    mockInvoke.mockResolvedValue(tx);
    const result = await transactionGateway.buyHolding(buyDto);
    expect(result).toEqual({ status: "ok", data: tx });
    expect(mockInvoke).toHaveBeenCalledWith("buy_holding", { dto: buyDto });
  });

  it("buyHolding returns error on failure", async () => {
    const err: AccountError = {
      code: "AccountNotFound",
      account_id: "acc-1",
    };
    mockInvoke.mockRejectedValue(err);
    const result = await transactionGateway.buyHolding(buyDto);
    expect(result).toEqual({ status: "error", error: err });
  });

  // ── sellHolding ─────────────────────────────────────────────────────────────

  it("sellHolding returns Transaction on success", async () => {
    const sellDto: SellHoldingDTO = {
      account_id: "acc-1",
      asset_id: "asset-1",
      date: "2024-02-01",
      quantity: "0.5",
      unit_price: 110_000_000,
      exchange_rate: 1_000_000,
      fees: 0,
      total_amount: null,
      note: null,
    };
    const tx = makeTx();
    mockInvoke.mockResolvedValue(tx);
    const result = await transactionGateway.sellHolding(sellDto);
    expect(result).toEqual({ status: "ok", data: tx });
    expect(mockInvoke).toHaveBeenCalledWith("sell_holding", { dto: sellDto });
  });

  it("sellHolding returns Oversell error", async () => {
    const sellDto: SellHoldingDTO = {
      account_id: "acc-1",
      asset_id: "asset-1",
      date: "2024-02-01",
      quantity: "999",
      unit_price: 100_000_000,
      exchange_rate: 1_000_000,
      fees: 0,
      total_amount: null,
      note: null,
    };
    const err: AccountError = {
      code: "Oversell",
      available: "0.5",
      requested: "999",
    };
    mockInvoke.mockRejectedValue(err);
    const result = await transactionGateway.sellHolding(sellDto);
    expect(result).toEqual({ status: "error", error: err });
  });

  // ── correctTransaction ───────────────────────────────────────────────────────

  it("correctTransaction returns updated Transaction on success", async () => {
    const dto: Omit<CorrectTransactionDTO, "account_id" | "transaction_id"> = {
      date: "2024-01-20",
      quantity: "2",
      unit_price: 90_000_000,
      exchange_rate: 1_000_000,
      fees: 0,
      total_amount: null,
      note: null,
    };
    const tx = makeTx();
    mockInvoke.mockResolvedValue(tx);
    const result = await transactionGateway.correctTransaction("tx-1", "acc-1", dto);
    expect(result).toEqual({ status: "ok", data: tx });
    expect(mockInvoke).toHaveBeenCalledWith("correct_transaction", {
      dto: { ...dto, account_id: "acc-1", transaction_id: "tx-1" },
    });
  });

  it("correctTransaction returns error on failure", async () => {
    const err: AccountError = { code: "TransactionNotFound" };
    mockInvoke.mockRejectedValue(err);
    const dto: Omit<CorrectTransactionDTO, "account_id" | "transaction_id"> = {
      date: "2024-01-20",
      quantity: "2",
      unit_price: 90_000_000,
      exchange_rate: 1_000_000,
      fees: 0,
      total_amount: null,
      note: null,
    };
    const result = await transactionGateway.correctTransaction("tx-1", "acc-1", dto);
    expect(result).toEqual({ status: "error", error: err });
  });

  // ── cancelTransaction ────────────────────────────────────────────────────────

  it("cancelTransaction returns null on success", async () => {
    mockInvoke.mockResolvedValue(null);
    const result = await transactionGateway.cancelTransaction("tx-1", "acc-1");
    expect(result).toEqual({ status: "ok", data: null });
    expect(mockInvoke).toHaveBeenCalledWith("cancel_transaction", {
      dto: { account_id: "acc-1", transaction_id: "tx-1" },
    });
  });

  it("cancelTransaction returns error on failure", async () => {
    const err: AccountError = { code: "TransactionNotFound" };
    mockInvoke.mockRejectedValue(err);
    const result = await transactionGateway.cancelTransaction("tx-1", "acc-1");
    expect(result).toEqual({ status: "error", error: err });
  });

  // FRA-041 — removes every line of an operation group.
  it("removeOperationGroup sends the account and the group", async () => {
    mockInvoke.mockResolvedValue(null);
    const result = await transactionGateway.removeOperationGroup("acc-1", "g-1");
    expect(result).toEqual({ status: "ok", data: null });
    expect(mockInvoke).toHaveBeenCalledWith("remove_operation_group", {
      accountId: "acc-1",
      operationGroupId: "g-1",
    });
  });

  // ── getTransactions ──────────────────────────────────────────────────────────

  it("getTransactions returns list on success", async () => {
    const txList = [makeTx()];
    mockInvoke.mockResolvedValue(txList);
    const result = await transactionGateway.getTransactions("acc-1", "asset-1");
    expect(result).toEqual({ status: "ok", data: txList });
    expect(mockInvoke).toHaveBeenCalledWith("get_transactions", {
      accountId: "acc-1",
      assetId: "asset-1",
    });
  });

  // ── getAssetIdsForAccount ────────────────────────────────────────────────────

  it("getAssetIdsForAccount returns string list on success", async () => {
    mockInvoke.mockResolvedValue(["asset-1", "asset-2"]);
    const result = await transactionGateway.getAssetIdsForAccount("acc-1");
    expect(result).toEqual({ status: "ok", data: ["asset-1", "asset-2"] });
    expect(mockInvoke).toHaveBeenCalledWith("get_asset_ids_for_account", {
      accountId: "acc-1",
    });
  });

  it("getAssetIdsForAccount surfaces DatabaseError on repo failure", async () => {
    const err: AccountError = { code: "DatabaseError" };
    mockInvoke.mockRejectedValue(err);
    const result = await transactionGateway.getAssetIdsForAccount("acc-1");
    expect(result).toEqual({ status: "error", error: err });
  });

  // ── recordAssetPrice ─────────────────────────────────────────────────────────

  it("recordAssetPrice returns null on success", async () => {
    mockInvoke.mockResolvedValue(null);
    const result = await transactionGateway.recordAssetPrice("asset-1", "2024-01-15", 150.5);
    expect(result).toEqual({ status: "ok", data: null });
    expect(mockInvoke).toHaveBeenCalledWith("record_asset_price", {
      assetId: "asset-1",
      date: "2024-01-15",
      price: 150.5,
    });
  });

  it("recordAssetPrice surfaces price-side DatabaseError on repo failure", async () => {
    const err: AssetError = { code: "DatabaseError" };
    mockInvoke.mockRejectedValue(err);
    const result = await transactionGateway.recordAssetPrice("asset-1", "2024-01-15", 150.5);
    expect(result).toEqual({ status: "error", error: err });
  });
});
