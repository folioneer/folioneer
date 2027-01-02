import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { AccountDeletionSummary, TransferToDelete } from "@/bindings";
import { isCashAsset } from "@/lib/cashAsset";
import { useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { CheckboxField } from "@/ui/components/field/CheckboxField";
import { ConfirmationDialog, Dialog } from "@/ui/components/modal/Dialog";
import { formatIsoDateNumeric } from "@/ui/format/date";
import { lostWithHistory } from "../shared/presenter";
import type { useAccountTable } from "./useAccountTable";

export type AccountDeletion = Pick<
  ReturnType<typeof useAccountTable>,
  | "deleteData"
  | "deleteSummary"
  | "deleteDialog"
  | "deleteError"
  | "handleDeleteCancel"
  | "handleDeleteConfirm"
>;

/** What the accounts table says before it deletes an account, or why it does not. */
export function AccountDeletionDialogs({ deletion }: { deletion: AccountDeletion }) {
  const { t } = useTranslation();
  const { deleteData, deleteSummary, deleteDialog, deleteError } = deletion;
  if (!deleteData || !deleteSummary) return null;
  const confirmation = {
    isOpen: true,
    onCancel: deletion.handleDeleteCancel,
    onConfirm: deletion.handleDeleteConfirm,
    title: t("account.delete_confirm_title"),
    confirmLabel: t("action.delete"),
    cancelLabel: t("action.cancel"),
    variant: "danger" as const,
    confirmId: "confirm-delete-account",
    error: deleteError && t(deleteError.key, deleteError.vars),
  };
  if (deleteDialog === "blocked") {
    return (
      <TransfersToDelete
        name={deleteData.name}
        transfers={deleteSummary.transfers}
        onClose={deletion.handleDeleteCancel}
      />
    );
  }
  if (deleteDialog === "reinforced") {
    return (
      <HistoryDeletion name={deleteData.name} summary={deleteSummary} confirmation={confirmation} />
    );
  }
  // ACC-018 — an account never used is deleted after one confirmation.
  return (
    <ConfirmationDialog
      {...confirmation}
      message={t("account.delete_confirm_message", { name: deleteData.name })}
    />
  );
}

interface HistoryDeletionProps {
  name: string;
  summary: AccountDeletionSummary;
  confirmation: Omit<Parameters<typeof ConfirmationDialog>[0], "message">;
}

/** ACC-019 — what is lost with the account's history, and the box to tick before it goes. */
function HistoryDeletion({ name, summary, confirmation }: HistoryDeletionProps) {
  const { t } = useTranslation();
  const [isAcknowledged, setIsAcknowledged] = useState(false);
  return (
    <ConfirmationDialog
      {...confirmation}
      busy={!isAcknowledged}
      above={
        <>
          <p className="leading-relaxed">{t("account.delete_history_message", { name })}</p>
          <ul id="delete-account-lost" className="my-2 list-disc pl-6 leading-relaxed">
            {lostWithHistory(summary).map(({ key, count }) => (
              <li key={key}>{t(key, { count })}</li>
            ))}
          </ul>
        </>
      }
      message={t("account.delete_history_past_figures")}
      below={
        <div className="mt-4">
          <CheckboxField
            id="delete-account-acknowledge"
            label={t("account.delete_history_acknowledge")}
            checked={isAcknowledged}
            onChange={setIsAcknowledged}
          />
        </div>
      }
    />
  );
}

interface TransfersToDeleteProps {
  name: string;
  transfers: TransferToDelete[];
  onClose: () => void;
}

/** ACC-019B — the transfers that keep the account from being deleted, the oldest first. */
function TransfersToDelete({ name, transfers, onClose }: TransfersToDeleteProps) {
  const { t, i18n } = useTranslation();
  const assets = useAppStore((state) => state.assets);
  const moved = (assetId: string) =>
    isCashAsset(assetId)
      ? t("account.delete_blocked_cash")
      : (assets.find(({ id }) => id === assetId)?.name ?? "—");
  const other = ({ end, other_account_name, other_account_archived }: TransferToDelete) => {
    const way = end === "Sending" ? "to" : "from";
    const archived = other_account_archived ? "_archived" : "";
    return t(`account.delete_blocked_${way}${archived}`, { account: other_account_name });
  };
  return (
    <Dialog
      id="delete-account-blocked"
      isOpen
      onClose={onClose}
      title={t("account.delete_blocked_title")}
      maxWidth="max-w-lg"
      actions={
        <Button id="delete-account-blocked-ok" variant="primary" onClick={onClose}>
          {t("action.close")}
        </Button>
      }
    >
      <p className="leading-relaxed">{t("account.delete_blocked_message", { name })}</p>
      <ul
        id="delete-account-transfers"
        className="my-3 divide-y divide-m3-outline/10 rounded-xl bg-m3-surface-container-low text-sm"
      >
        {transfers.map((transfer) => (
          <li key={transfer.transfer_id} className="flex gap-3 px-4 py-2">
            <span className="tabular-nums">
              {formatIsoDateNumeric(transfer.date, i18n.language)}
            </span>
            <span className="text-m3-on-surface">
              <span className="font-medium">{moved(transfer.asset_id)}</span> {other(transfer)}
            </span>
          </li>
        ))}
      </ul>
      {transfers.some((transfer) => transfer.account_archived) && (
        <p id="delete-account-own-archived" className="leading-relaxed">
          {t("account.delete_blocked_own_archived", { name })}
        </p>
      )}
    </Dialog>
  );
}
