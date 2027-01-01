import { useNavigate, useParams } from "@tanstack/react-router";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { JournalOperation, Transaction } from "@/bindings";
import { accountMutationErrorToI18n } from "@/features/accounts/shared/presenter";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";
import { useFigures } from "@/lib/useFigures";
import { sortedByName } from "@/ui/format/choiceOptions";
import type { I18nMessage } from "@/ui/format/i18n";
import { transactionGateway } from "../gateway";
import { rowOperation, type TransactionRowViewModel, toTransactionRow } from "../shared/presenter";

const UNKNOWN_ERROR: I18nMessage = { key: "error.Unknown" };

export function useTransactionList() {
  const { i18n } = useTranslation();
  const { accountId, assetId } = useParams({
    from: "/accounts/$accountId/transactions/$assetId",
  });
  const navigate = useNavigate();

  const accounts = useAppStore((s) => s.accounts);
  const assets = useAppStore((s) => s.assets);

  const [selectedAccountId, setSelectedAccountId] = useState(accountId);
  const [selectedAssetId, setSelectedAssetId] = useState<string | null>(assetId);

  const [assetIdsForAccount, setAssetIdsForAccount] = useState<string[]>([]);
  const [isLoadingAssets, setIsLoadingAssets] = useState(false);
  const [assetListError, setAssetListError] = useState<I18nMessage | null>(null);

  const [transactions, setTransactions] = useState<Transaction[]>([]);
  // TRF-062 — each part of a transfer's other account, by transaction id, from the journal.
  const [transferAccounts, setTransferAccounts] = useState<Map<string, string>>(new Map());
  // SHX-050 — the asset on the other side of each part of a share exchange, by transaction.
  const [exchangeAssets, setExchangeAssets] = useState<Map<string, string>>(new Map());
  // #524 — the parts of spin-offs, by transaction.
  const [spinOffParts, setSpinOffParts] = useState<Set<string>>(new Set());
  // FRA-052 — the operation each line shares with other lines, by transaction.
  const [operations, setOperations] = useState<Map<string, JournalOperation>>(new Map());
  const [isLoadingTransactions, setIsLoadingTransactions] = useState(false);
  const [transactionError, setTransactionError] = useState<I18nMessage | null>(null);

  const [sortDirection, setSortDirection] = useState<"asc" | "desc">("desc");

  const fetchAssetIds = useCallback(async (accId: string) => {
    setIsLoadingAssets(true);
    try {
      const res = await transactionGateway.getAssetIdsForAccount(accId);
      if (res.status === "ok") {
        setAssetIdsForAccount(res.data);
        setAssetListError(null);
      } else {
        setAssetListError(accountMutationErrorToI18n(res.error));
        setAssetIdsForAccount([]);
      }
    } catch (e) {
      logger.error("Failed to fetch asset IDs", { error: e });
      setAssetListError(UNKNOWN_ERROR);
      setAssetIdsForAccount([]);
    } finally {
      setIsLoadingAssets(false);
    }
  }, []);

  // TXL-024 / TXL-060 — the asset's transactions come from the account journal, in the
  // order asked for; the page does not reorder them.
  // Only the answer to the latest request is shown; an earlier one arriving late is dropped.
  const latestRequest = useRef(0);
  // F29 — the loading state shows for a first load or a change of asset only; a flip of the
  // order or a refresh after a change keeps the current rows on screen.
  // The answer is what was read, or null when the read failed.
  const fetchTransactions = useCallback(
    async (
      accId: string,
      asId: string,
      newestFirst = true,
      showLoading = true,
    ): Promise<Transaction[] | null> => {
      const request = ++latestRequest.current;
      if (showLoading) setIsLoadingTransactions(true);
      setTransactionError(null);
      try {
        const res = await transactionGateway.getAccountJournal(accId, {
          asset_id: asId,
          transaction_type: null,
          newest_first: newestFirst,
        });
        const found = res.status === "ok" ? res.data.rows.map((row) => row.transaction) : null;
        if (request !== latestRequest.current) return found;
        setTransactions(found ?? []);
        if (res.status === "ok") {
          setTransferAccounts(
            new Map(
              res.data.rows.flatMap((row) =>
                row.transfer_account_id ? [[row.transaction.id, row.transfer_account_id]] : [],
              ),
            ),
          );
          setOperations(
            new Map(
              res.data.rows.flatMap((row) =>
                row.operation ? [[row.transaction.id, row.operation]] : [],
              ),
            ),
          );
          setSpinOffParts(
            new Set(
              res.data.rows.flatMap((row) =>
                row.share_exchange_spin_off ? [row.transaction.id] : [],
              ),
            ),
          );
          setExchangeAssets(
            new Map(
              res.data.rows.flatMap((row) =>
                row.share_exchange_asset_id
                  ? [[row.transaction.id, row.share_exchange_asset_id]]
                  : [],
              ),
            ),
          );
          return found;
        }
        setTransactionError(accountMutationErrorToI18n(res.error));
        return null;
      } catch (e) {
        if (request !== latestRequest.current) return null;
        logger.error("Failed to fetch transactions", { error: e });
        setTransactionError(UNKNOWN_ERROR);
        setTransactions([]);
        return null;
      } finally {
        if (request === latestRequest.current) setIsLoadingTransactions(false);
      }
    },
    [],
  );

  // Fetch on mount and whenever route params change (TXL-011)
  useEffect(() => {
    fetchAssetIds(accountId);
    fetchTransactions(accountId, assetId);
  }, [accountId, assetId, fetchAssetIds, fetchTransactions]);

  const handleAccountChange = useCallback(
    (newAccountId: string) => {
      setSelectedAccountId(newAccountId);
      setSelectedAssetId(null);
      setTransactions([]);
      setTransactionError(null);
      setSortDirection("desc");
      fetchAssetIds(newAccountId);
      // TXL-015 — the selected account reaches the URL for the header's Back; the route's
      // account and asset stay, so the mount fetch does not run again.
      navigate({
        to: "/accounts/$accountId/transactions/$assetId",
        params: { accountId, assetId },
        search: { selectedAccountId: newAccountId === accountId ? undefined : newAccountId },
        replace: true,
      });
    },
    [fetchAssetIds, navigate, accountId, assetId],
  );

  const handleAssetChange = useCallback(
    (newAssetId: string) => {
      setSortDirection("desc");
      // TXL-052 — the blank choice: no asset, and the answer still awaited is dropped.
      if (newAssetId === "") {
        latestRequest.current++;
        setSelectedAssetId(null);
        setTransactions([]);
        return;
      }
      setSelectedAssetId(newAssetId);
      fetchTransactions(selectedAccountId, newAssetId);
    },
    [selectedAccountId, fetchTransactions],
  );

  const toggleSortDirection = useCallback(() => {
    const next = sortDirection === "asc" ? "desc" : "asc";
    setSortDirection(next);
    if (selectedAssetId) {
      fetchTransactions(selectedAccountId, selectedAssetId, next === "desc", false);
    }
  }, [sortDirection, selectedAccountId, selectedAssetId, fetchTransactions]);

  const refreshTransactions = useCallback(async (): Promise<Transaction[] | null> => {
    if (!selectedAssetId) return null;
    return fetchTransactions(selectedAccountId, selectedAssetId, sortDirection === "desc", false);
  }, [selectedAccountId, selectedAssetId, sortDirection, fetchTransactions]);

  // Re-fetch on TransactionUpdated so a correction/move reflects without a navigate-away.
  useEffect(() => {
    const unlistenPromise = transactionGateway.subscribeToEvents((type) => {
      if (type === "TransactionUpdated") {
        refreshTransactions();
      }
    });
    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
    };
  }, [refreshTransactions]);

  const handleDeleteSuccess = useCallback(async () => {
    const remaining = await refreshTransactions();
    if (remaining?.length === 0) {
      navigate({
        to: "/accounts/$accountId",
        params: { accountId: selectedAccountId },
      });
    }
  }, [refreshTransactions, selectedAccountId, navigate]);

  const handleEditSuccess = useCallback(async () => {
    await refreshTransactions();
  }, [refreshTransactions]);

  const retryAssetList = useCallback(() => {
    fetchAssetIds(selectedAccountId);
  }, [selectedAccountId, fetchAssetIds]);

  // A retry keeps the order the user chose (TXL-024) and shows the loading state (F29).
  const retryTransactions = useCallback(() => {
    if (selectedAssetId) {
      fetchTransactions(selectedAccountId, selectedAssetId, sortDirection === "desc");
    }
  }, [selectedAccountId, selectedAssetId, sortDirection, fetchTransactions]);

  const rows = useFigures<TransactionRowViewModel[]>(() => {
    return transactions.map((tx) => {
      const asset = assets.find((a) => a.id === tx.asset_id);
      const account = accounts.find((a) => a.id === tx.account_id);
      const other = accounts.find((a) => a.id === transferAccounts.get(tx.id));
      const exchanged = assets.find((a) => a.id === exchangeAssets.get(tx.id));
      return {
        ...toTransactionRow(
          tx,
          asset?.name ?? tx.asset_id,
          account?.name ?? tx.account_id,
          other ? { id: other.id, name: other.name } : null,
        ),
        shareExchangeAsset: exchanged ? { id: exchanged.id, name: exchanged.name } : null,
        shareExchangeSpinOff: spinOffParts.has(tx.id),
        operation: rowOperation(tx.operation_group_id, operations.get(tx.id), assets),
      };
    });
  }, [transactions, transferAccounts, exchangeAssets, spinOffParts, operations, assets, accounts]);

  const sortedTransactions = rows;

  const transactionById = useMemo(() => {
    const map = new Map<string, Transaction>();
    for (const tx of transactions) map.set(tx.id, tx);
    return map;
  }, [transactions]);

  // F34 — both pickers by name.
  const assetOptions = useMemo(() => {
    const options = assetIdsForAccount.map((id) => {
      const asset = assets.find((a) => a.id === id);
      return { value: id, label: asset?.name ?? id };
    });
    return sortedByName(options, (option) => option.label, i18n.language);
  }, [assetIdsForAccount, assets, i18n.language]);

  const accountOptions = useMemo(() => {
    const options = accounts.map((a) => ({ value: a.id, label: a.name }));
    return sortedByName(options, (option) => option.label, i18n.language);
  }, [accounts, i18n.language]);

  return {
    selectedAccountId,
    selectedAssetId,
    accountOptions,
    assetOptions,
    isLoadingAssets,
    assetListError,
    isLoadingTransactions,
    transactionError,
    sortDirection,
    sortedTransactions,
    transactions,
    transactionById,
    handleAccountChange,
    handleAssetChange,
    toggleSortDirection,
    handleDeleteSuccess,
    handleEditSuccess,
    retryAssetList,
    retryTransactions,
  };
}
