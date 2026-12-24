import type { AccountDetailsResponse, AgentRecording } from "@/bindings";
import { isCashAsset } from "@/lib/cashAsset";
import { isPositiveQuantity, microToFormatted } from "@/lib/microUnits";

/** What the account page's header and its empty states show of the account (ACD-034, CSH-094). */
export interface AccountSummaryViewModel {
  accountName: string;
  holdingCount: number;
  isEmpty: boolean;
  isAllClosed: boolean;
  /** True when there is at least one closed holding to display (ACD-048). */
  hasClosedHoldings: boolean;
  /** Formatted total Global Value (cash + priced holdings, 2 decimals, CSH-094). */
  totalGlobalValue: string;
  /** Raw total Global Value in micro-units (CSH-094). */
  totalGlobalValueRaw: number;
  /** True when the account currently holds a non-zero cash balance (CSH-019/095). */
  hasCashHolding: boolean;
  /** MKT-208 — how many active holdings have an outdated price (MKT-206). */
  outdatedPriceCount: number;
  /** AGT-069 — the AI agent and the session that created the account; null for the owner's. */
  createdBy: AgentRecording | null;
}

export function toAccountSummary(response: AccountDetailsResponse): AccountSummaryViewModel {
  // CSH-098 — exclude the cash holding from the active count used for empty/all-closed
  // gating, otherwise an account with only a cash holding would never trigger the
  // "no positions yet" empty state nor the closed-only message.
  const nonCashActive = response.holdings.filter((h) => !isCashAsset(h.asset_id));
  const hasCashHolding = response.holdings.some(
    (h) => isCashAsset(h.asset_id) && isPositiveQuantity(h.quantity),
  );
  return {
    accountName: response.account_name,
    holdingCount: response.total_holding_count,
    // CSH-098 — cash is excluded from both counts. With eager cash, every account
    // has a Cash Holding (total_holding_count >= 1), so these key off non-cash active
    // holdings + closed holdings only, never the raw count.
    isEmpty: nonCashActive.length === 0 && response.closed_holdings.length === 0,
    isAllClosed: nonCashActive.length === 0 && response.closed_holdings.length > 0,
    hasClosedHoldings: response.closed_holdings.length > 0,
    totalGlobalValue: microToFormatted(response.total_global_value, 2),
    totalGlobalValueRaw: response.total_global_value,
    hasCashHolding,
    outdatedPriceCount: response.outdated_price_count,
    createdBy: response.created_by,
  };
}
