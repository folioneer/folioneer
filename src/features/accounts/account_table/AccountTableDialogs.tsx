import { useTranslation } from "react-i18next";
import { ConfirmationDialog } from "@/ui/components/modal/Dialog";
import { type AccountDeletion, AccountDeletionDialogs } from "./AccountDeletionDialogs";
import type { useAccountArchiving } from "./useAccountArchiving";

interface AccountTableDialogsProps {
  archiving: ReturnType<typeof useAccountArchiving>;
  deletion: AccountDeletion;
}

/** What the accounts table asks before it archives or deletes an account. */
export function AccountTableDialogs({ archiving, deletion }: AccountTableDialogsProps) {
  const { t } = useTranslation();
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
      <AccountDeletionDialogs deletion={deletion} />
    </>
  );
}
