import { useCallback } from "react";
import { create } from "zustand";
import type { I18nMessage } from "@/ui/format/i18n";

/** The deposit asked for: the account it is for, and the date it starts from (CSH-081A). */
interface DepositRequest {
  accountId: string;
  date: string;
}

interface DepositRequestState {
  request: DepositRequest | null;
  open: (request: DepositRequest) => void;
  close: () => void;
}

/**
 * A refused purchase's request for a deposit. It opens over the purchase, which keeps its
 * values. The shell hosts the deposit (`DepositMount`, F26).
 */
export const useDepositRequest = create<DepositRequestState>((set) => ({
  request: null,
  open: (request) => set({ request }),
  close: () => set({ request: null }),
}));

/**
 * CSH-081A — what a purchase form offers under its refusal: null unless it was refused for lack
 * of cash. Asking for the deposit takes the refusal away, which the deposit may make untrue.
 */
export function useMissingDeposit(
  refusal: I18nMessage | null,
  clearRefusal: () => void,
  { accountId, date }: DepositRequest,
): (() => void) | null {
  const open = useDepositRequest((state) => state.open);
  const askDeposit = useCallback(() => {
    clearRefusal();
    open({ accountId, date });
  }, [clearRefusal, open, accountId, date]);
  return refusal?.key === "transaction.purchase_insufficient_cash" ? askDeposit : null;
}
