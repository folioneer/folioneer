import { useTranslation } from "react-i18next";
import { ConfirmationDialog } from "@/ui/components/modal/Dialog";
import type { useAccountArchiving } from "./useAccountArchiving";
import type { useAccountTable } from "./useAccountTable";

interface AccountTableDialogsProps {
  archiving: ReturnType<typeof useAccountArchiving>;
  deletion: Pick<
    ReturnType<typeof useAccountTable>,
    | "deleteData"
    | "deleteSummary"
    | "deleteDialog"
    | "deleteError"
    | "handleDeleteCancel"
    | "handleDeleteConfirm"
  >;
}

/** What the accounts table asks before it archives or deletes an account. */
export function AccountTableDialogs({ archiving, deletion }: AccountTableDialogsProps) {
  const { t } = useTranslation();
  const { deleteData, deleteSummary, deleteDialog, deleteError } = deletion;
  return (
    <>
      {/* ACC-060 — archiving is confirmed; a refusal is told inside the dialog */}
      <ConfirmationDialog
        isOpen={archiving.asked !== null}
        onCancel={archiving.cancel}
        onConfirm={archiving.confirm}
        title={t("account.archive_confirm_title")}
        message={t("account.archive_confirm_message", { name: archiving.asked?.name ?? "" })}
        confirmLabel={t("account.action_archive")}
        cancelLabel={t("action.cancel")}
        variant="default"
        confirmId="confirm-archive-account"
        error={archiving.error && t(archiving.error.key, archiving.error.vars)}
      />
      {/* ACC-018 — standard confirmation dialog for an account never used */}
      <ConfirmationDialog
        isOpen={deleteDialog === "standard"}
        onCancel={deletion.handleDeleteCancel}
        onConfirm={deletion.handleDeleteConfirm}
        title={t("account.delete_confirm_title")}
        message={t("account.delete_confirm_message", {
          name: deleteData?.name ?? "",
        })}
        confirmLabel={t("action.delete")}
        cancelLabel={t("action.cancel")}
        variant="danger"
        confirmId="confirm-delete-account"
        error={deleteError && t(deleteError.key, deleteError.vars)}
      />
      {/* ACC-019 — reinforced confirmation dialog for an account with a transaction */}
      <ConfirmationDialog
        isOpen={deleteDialog === "reinforced"}
        onCancel={deletion.handleDeleteCancel}
        onConfirm={deletion.handleDeleteConfirm}
        title={t("account.delete_confirm_title")}
        message={t("account.delete_confirm_message_non_empty", {
          name: deleteData?.name ?? "",
          holdingCount: deleteSummary?.holding_count ?? 0,
          transactionCount: deleteSummary?.transaction_count ?? 0,
        })}
        confirmLabel={t("action.delete")}
        cancelLabel={t("action.cancel")}
        variant="danger"
        confirmId="confirm-delete-account"
        error={deleteError && t(deleteError.key, deleteError.vars)}
      />
    </>
  );
}
