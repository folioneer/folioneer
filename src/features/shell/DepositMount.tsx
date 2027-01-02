import { useEffect } from "react";
import { DepositTransactionModal } from "@/features/account_details/deposit_transaction/DepositTransactionModal";
import { useDepositRequest } from "@/lib/depositRequest";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";

/** Shell-level mount of the deposit a refused purchase leads to (CSH-081A). */
export function DepositMount() {
  const request = useDepositRequest((state) => state.request);
  const close = useDepositRequest((state) => state.close);
  const account = useAppStore((state) => state.accounts.find((a) => a.id === request?.accountId));

  useEffect(() => {
    logger.info("[DepositMount] mounted");
  }, []);

  if (!request || !account) return null;

  return (
    <DepositTransactionModal
      isOpen
      onClose={close}
      accountId={account.id}
      accountName={account.name}
      accountCurrency={account.currency}
      startDate={request.date}
      onSubmitSuccess={close}
    />
  );
}
