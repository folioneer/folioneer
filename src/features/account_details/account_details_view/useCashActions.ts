import { useCallback, useState } from "react";
import { useOpenOnModalParam } from "@/lib/modalSearch";

interface CashActionsInput {
  /** An archived account: no form opens. */
  isClosedToRecording: boolean;
  /** Reads the account's details again. */
  retry: () => void;
}

/** One form of the cash row: whether it is open, and what opens and closes it. */
function useCashForm({ isClosedToRecording, retry }: CashActionsInput) {
  const [open, setOpen] = useState(false);
  const handleOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setOpen(true);
  }, [isClosedToRecording]);
  const handleClose = useCallback(() => setOpen(false), []);
  const handleSuccess = useCallback(() => {
    setOpen(false);
    retry();
  }, [retry]);
  return { open, handleOpen, handleClose, handleSuccess };
}

/** The forms the cash row of the account details view opens (CSH-091). */
export function useCashActions(input: CashActionsInput) {
  const deposit = useCashForm(input);
  const withdrawal = useCashForm(input);
  const accountFee = useCashForm(input);
  // #1671 — the first steps' "Enter the available cash".
  useOpenOnModalParam("available-cash", deposit.handleOpen);

  return {
    depositOpen: deposit.open,
    handleDepositOpen: deposit.handleOpen,
    handleDepositClose: deposit.handleClose,
    handleDepositSuccess: deposit.handleSuccess,
    withdrawalOpen: withdrawal.open,
    handleWithdrawalOpen: withdrawal.handleOpen,
    handleWithdrawalClose: withdrawal.handleClose,
    handleWithdrawalSuccess: withdrawal.handleSuccess,
    accountFeeOpen: accountFee.open,
    handleAccountFeeOpen: accountFee.handleOpen,
    handleAccountFeeClose: accountFee.handleClose,
    handleAccountFeeSuccess: accountFee.handleSuccess,
  };
}
