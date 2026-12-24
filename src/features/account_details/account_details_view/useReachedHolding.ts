import { useNavigate, useSearch } from "@tanstack/react-router";
import { useEffect } from "react";

/**
 * MKT-209 — the page reached with `?holding=<asset>` shows that holding's row and gives it the
 * focus, once the holdings are read; the param is then cleared, so going back does not do it
 * again.
 */
export function useReachedHolding(accountId: string, areHoldingsRead: boolean): void {
  const { holding } = useSearch({ strict: false }) as { holding?: string };
  const navigate = useNavigate();
  useEffect(() => {
    if (!holding || !areHoldingsRead) return;
    const row = document.getElementById(`holding-row-${holding}`);
    if (row) {
      // A row nothing can be done on, an archived asset's, is out of the tab order.
      if (!row.hasAttribute("tabindex")) row.tabIndex = -1;
      row.scrollIntoView({ block: "center" });
      row.focus({ preventScroll: true });
    }
    navigate({ to: "/accounts/$accountId", params: { accountId }, search: {}, replace: true });
  }, [holding, areHoldingsRead, accountId, navigate]);
}
