import { useOpenOnModalParam } from "@/lib/modalSearch";
import { type FormOpeningInput, useFormOpening } from "./useFormOpening";

/** The forms the cash row of the account details view opens (CSH-091). */
export function useCashActions(input: FormOpeningInput) {
  const deposit = useFormOpening(input);
  const withdrawal = useFormOpening(input);
  const accountFee = useFormOpening(input);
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
