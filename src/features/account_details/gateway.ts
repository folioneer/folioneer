import type {
  AccountDetailsResponse,
  AccountError,
  Asset,
  AssetError,
  AssetPrice,
  CashTransferDTO,
  CashTransferPreview,
  CorrectCashTransferDTO,
  CorrectShareExchangeDTO,
  CorrectTransferDTO,
  CorrectWriteOffDTO,
  CreateFeeScheduleDTO,
  DeleteHoldingNoteDTO,
  DepositDTO,
  DividendDTO,
  DividendError,
  Event,
  FeeSchedule,
  FetchAccountAssetPricesError,
  FractionDTO,
  FractionView,
  FreeSharesDTO,
  FreeSharesError,
  HoldingLots,
  HoldingNote,
  HoldingSnapshot,
  InterestError,
  ManagementFeeDTO,
  ManagementFeeError,
  ManagementFeeRemoval,
  OpenHoldingDTO,
  OpenHoldingError,
  OpeningBalanceDraft,
  OpeningBalancePreview,
  PriceFetchFailure,
  PriceFetchFailuresError,
  PriceHistoryBackfillError,
  PriceHistoryBackfillOutcome,
  RecordInterestDTO,
  RecordSplitDTO,
  Result,
  ShareExchangeDTO,
  ShareExchangeError,
  ShareExchangeView,
  SplitError,
  StockSplitDraft,
  StockSplitPreview,
  Transaction,
  TransactionDraft,
  TransactionDraftError,
  TransactionPreview,
  TransferDTO,
  TransferError,
  TransferView,
  UpdateFeeScheduleDTO,
  UpsertHoldingNoteDTO,
  WithdrawalDTO,
  WriteOffDTO,
  WriteOffError,
} from "@/bindings";
import { commands, events } from "@/bindings";
import type { CorrectTransactionFields } from "@/features/transactions/shared/types";
import { useAppStore } from "@/lib/store";

export const accountDetailsGateway = {
  // CBM-034 — a holding's lots, every one, oldest first; none under the weighted average.
  async getHoldingLots(
    accountId: string,
    assetId: string,
  ): Promise<Result<HoldingLots, AccountError>> {
    return await commands.getHoldingLots(accountId, assetId);
  },

  // `asOfDate` selects the valuation date: null/omitted is the live view (today),
  // an ISO "YYYY-MM-DD" reconstructs the account read-only as of that past date.
  async getAccountDetails(
    accountId: string,
    asOfDate?: string | null,
  ): Promise<Result<AccountDetailsResponse, AccountError>> {
    return commands.getAccountDetails(accountId, asOfDate ?? null);
  },

  // MKT-221 — why this device's last fetch left each asset unpriced.
  async getPriceFetchFailures(): Promise<Result<PriceFetchFailure[], PriceFetchFailuresError>> {
    return commands.getPriceFetchFailures();
  },

  async recordAssetPrice(
    assetId: string,
    date: string,
    price: number,
  ): Promise<Result<null, AssetError>> {
    return commands.recordAssetPrice(assetId, date, price);
  },

  async getAssetPrices(assetId: string): Promise<Result<AssetPrice[], AssetError>> {
    return commands.getAssetPrices(assetId);
  },

  async updateAssetPrice(
    assetId: string,
    originalDate: string,
    newDate: string,
    newPrice: number,
  ): Promise<Result<null, AssetError>> {
    return commands.updateAssetPrice(assetId, originalDate, newDate, newPrice);
  },

  async deleteAssetPrice(assetId: string, date: string): Promise<Result<null, AssetError>> {
    return commands.deleteAssetPrice(assetId, date);
  },

  async openHolding(dto: OpenHoldingDTO): Promise<Result<Transaction, OpenHoldingError>> {
    return commands.openHolding(dto);
  },

  async recordDeposit(dto: DepositDTO): Promise<Result<Transaction, AccountError>> {
    return commands.recordDeposit(dto);
  },

  async recordWithdrawal(dto: WithdrawalDTO): Promise<Result<Transaction, AccountError>> {
    return commands.recordWithdrawal(dto);
  },

  async recordDividend(dto: DividendDTO): Promise<Result<Transaction, DividendError>> {
    return commands.recordDividend(dto);
  },

  // FSD-022 — record a zero-cost free-share distribution attributed to a held asset.
  async recordFreeShares(dto: FreeSharesDTO): Promise<Result<Transaction, FreeSharesError>> {
    return commands.recordFreeShares(dto);
  },

  // FRA-025 — the Fraction recording free shares with it would make, nothing written.
  async previewFreeSharesFraction(
    dto: FreeSharesDTO,
  ): Promise<Result<FractionView | null, FreeSharesError>> {
    return commands.previewFreeSharesFraction(dto);
  },

  async recordWriteOff(dto: WriteOffDTO): Promise<Result<Transaction, WriteOffError>> {
    return commands.recordWriteOff(dto);
  },

  async correctWriteOff(dto: CorrectWriteOffDTO): Promise<Result<Transaction, AccountError>> {
    return commands.correctWriteOff(dto);
  },

  // TRF-050–057 — the window's transfer: recorded, corrected, read as one, and its rate.
  async recordTransfer(dto: TransferDTO): Promise<Result<Transaction[], TransferError>> {
    return commands.recordTransfer(dto);
  },

  async correctTransfer(dto: CorrectTransferDTO): Promise<Result<Transaction[], TransferError>> {
    return commands.correctTransfer(dto);
  },

  async getTransfer(transferId: string): Promise<Result<TransferView, TransferError>> {
    return commands.getTransfer(transferId);
  },

  async getTransferRate(
    fromAccountId: string,
    toAccountId: string,
    date: string,
  ): Promise<Result<number | null, TransferError>> {
    return commands.getTransferRate(fromAccountId, toAccountId, date);
  },

  // #619 (window.md § cash-transfer-form) — the window's cash transfer: recorded, corrected
  // and each previewed (TRF-072B).
  async recordCashTransfer(dto: CashTransferDTO): Promise<Result<Transaction[], TransferError>> {
    return commands.recordCashTransfer(dto);
  },

  async correctCashTransfer(
    dto: CorrectCashTransferDTO,
  ): Promise<Result<Transaction[], TransferError>> {
    return commands.correctCashTransfer(dto);
  },

  async previewCashTransfer(
    dto: CashTransferDTO,
  ): Promise<Result<CashTransferPreview, TransferError>> {
    return commands.previewCashTransfer(dto);
  },

  async previewCashTransferCorrection(
    dto: CorrectCashTransferDTO,
  ): Promise<Result<CashTransferPreview, TransferError>> {
    return commands.previewCashTransferCorrection(dto);
  },

  // #521 (window.md § share-exchange-form) — the window's share exchange: recorded, previewed
  // (SHX-052), corrected and read as one (SHX-050).
  async recordShareExchange(
    dto: ShareExchangeDTO,
  ): Promise<Result<Transaction[], ShareExchangeError>> {
    return commands.recordShareExchange(dto);
  },

  async previewShareExchange(
    dto: ShareExchangeDTO,
  ): Promise<Result<ShareExchangeView, ShareExchangeError>> {
    return commands.previewShareExchange(dto);
  },

  async correctShareExchange(
    dto: CorrectShareExchangeDTO,
  ): Promise<Result<Transaction[], ShareExchangeError>> {
    return commands.correctShareExchange(dto);
  },

  async getShareExchange(
    shareExchangeId: string,
  ): Promise<Result<ShareExchangeView, ShareExchangeError>> {
    return commands.getShareExchange(shareExchangeId);
  },

  // #521 — the assets a share exchange can bring in, as the core lists them (no Cash Asset).
  async getNonCashAssets(): Promise<Result<Asset[], AssetError>> {
    return commands.getNonCashAssets();
  },

  // SPL-010/020 — record a stock split rescaling a held position at its date.
  async recordSplit(dto: RecordSplitDTO): Promise<Result<Transaction, SplitError>> {
    return commands.recordSplit(dto);
  },

  // FRA-025 — the Fraction recording a split with it would make, nothing written.
  async previewSplitFraction(
    dto: RecordSplitDTO,
  ): Promise<Result<FractionView | null, SplitError>> {
    return commands.previewSplitFraction(dto);
  },

  // FRA-013A — the operations a Fraction of the asset recorded alone may name, newest first.
  async getFractionOperations(
    accountId: string,
    assetId: string,
  ): Promise<Result<Transaction[], AccountError>> {
    return commands.getFractionOperations(accountId, assetId);
  },

  // FRA-025A — the Fraction recording it alone would make, nothing written.
  async previewFraction(dto: FractionDTO): Promise<Result<FractionView, AccountError>> {
    return commands.previewFraction(dto);
  },

  // FRA-010 / FRA-013A — record a Fraction alone, in the group of the operation it names.
  async recordFraction(dto: FractionDTO): Promise<Result<Transaction, AccountError>> {
    return commands.recordFraction(dto);
  },

  // INT-023/024 — record a zero-cost interest credit on a held asset or the cash line.
  async recordInterest(dto: RecordInterestDTO): Promise<Result<Transaction, InterestError>> {
    return commands.recordInterest(dto);
  },

  // FEE-022/028 — record a one-off management fee, as a percentage of the held quantity
  // or as the quantity the holding should end at.
  async recordManagementFee(
    dto: ManagementFeeDTO,
  ): Promise<Result<Transaction, ManagementFeeError>> {
    return commands.recordManagementFee(dto);
  },

  // FEE-029 — what a one-off fee entered by its resulting quantity would remove.
  async previewManagementFee(
    accountId: string,
    assetId: string,
    date: string,
    resultingQuantity: string,
  ): Promise<Result<ManagementFeeRemoval, ManagementFeeError>> {
    return commands.previewManagementFee(accountId, assetId, date, resultingQuantity);
  },

  // FEE-030 — create the recurring fee schedule for an (account, asset) pair.
  async createFeeSchedule(dto: CreateFeeScheduleDTO): Promise<Result<FeeSchedule, AccountError>> {
    return commands.createFeeSchedule(dto);
  },

  // FEE-060/061 — edit the rate / end date / active flag of an existing schedule.
  async updateFeeSchedule(dto: UpdateFeeScheduleDTO): Promise<Result<FeeSchedule, AccountError>> {
    return commands.updateFeeSchedule(dto);
  },

  // FEE-062 — remove the schedule for an (account, asset) pair.
  async deleteFeeSchedule(accountId: string, assetId: string): Promise<Result<null, AccountError>> {
    return commands.deleteFeeSchedule(accountId, assetId);
  },

  // FEE-030 — load the existing schedule for an (account, asset) pair, or null.
  async getFeeSchedule(
    accountId: string,
    assetId: string,
  ): Promise<Result<FeeSchedule | null, AccountError>> {
    return commands.getFeeSchedule(accountId, assetId);
  },

  // HNO-020 — create or fully replace the note pinned to an (account, asset) pair.
  async upsertHoldingNote(dto: UpsertHoldingNoteDTO): Promise<Result<HoldingNote, AccountError>> {
    return commands.upsertHoldingNote(dto);
  },

  // HNO-021 — delete the note for an (account, asset) pair (no-op success when absent).
  async deleteHoldingNote(dto: DeleteHoldingNoteDTO): Promise<Result<null, AccountError>> {
    return commands.deleteHoldingNote(dto);
  },

  // CSH-111 — editing a cash Deposit/Withdrawal persists via correct_transaction.
  async correctTransaction(
    id: string,
    accountId: string,
    dto: CorrectTransactionFields,
  ): Promise<Result<Transaction, AccountError>> {
    return commands.correctTransaction({ ...dto, account_id: accountId, transaction_id: id });
  },

  // TRX-062 — checks a purchase or sale draft without writing: its first problem, or the
  // unit price and total recording would store.
  async validateTransactionDraft(
    draft: TransactionDraft,
  ): Promise<Result<TransactionPreview, TransactionDraftError>> {
    return commands.validateTransactionDraft(draft);
  },

  // SPL-062 — checks a split draft without writing: its first problem, or the factor,
  // the position before and after and the price to carry across the split.
  async validateStockSplitDraft(
    draft: StockSplitDraft,
  ): Promise<Result<StockSplitPreview, TransactionDraftError>> {
    return commands.validateStockSplitDraft(draft);
  },

  // TRX-066 — checks an opening balance draft without writing: its first problem, or
  // whether its zero cost calls for a warning (TRX-065).
  async validateOpeningBalanceDraft(
    draft: OpeningBalanceDraft,
  ): Promise<Result<OpeningBalancePreview, TransactionDraftError>> {
    return commands.validateOpeningBalanceDraft(draft);
  },

  // TDI-010 — holding quantity + VWAP average cost as of a date (trade-dialog insights).
  async getHoldingSnapshotAsOf(
    accountId: string,
    assetId: string,
    date: string,
  ): Promise<Result<HoldingSnapshot, AccountError>> {
    return commands.getHoldingSnapshotAsOf(accountId, assetId, date);
  },

  async fetchAccountAssetPrices(
    accountId: string,
  ): Promise<Result<null, FetchAccountAssetPricesError>> {
    return commands.fetchAccountAssetPrices(accountId);
  },

  async blockAssetPriceRefresh(assetId: string): Promise<Result<null, AssetError>> {
    return commands.blockAssetPriceRefresh(assetId);
  },

  async unblockAssetPriceRefresh(assetId: string): Promise<Result<null, AssetError>> {
    return commands.unblockAssetPriceRefresh(assetId);
  },

  // MKT-190 — fill the holding's price history over the period the account held it.
  async backfillHoldingPriceHistory(
    accountId: string,
    assetId: string,
  ): Promise<Result<PriceHistoryBackfillOutcome, PriceHistoryBackfillError>> {
    return commands.backfillHoldingPriceHistory(accountId, assetId);
  },

  async subscribeToEvents(callback: (type: Event["type"]) => void): Promise<() => void> {
    return events.event.listen((event) => {
      callback(event.payload.type);
    });
  },
};

/**
 * Asset catalog from the shared BE/FE cache (F28). Feature code reads the cache
 * through its own gateway rather than importing the store directly.
 */
export function useCachedAssets() {
  return useAppStore((state) => state.assets);
}

/** Account list from the shared BE/FE cache (F28). */
export function useCachedAccounts() {
  return useAppStore((state) => state.accounts);
}
