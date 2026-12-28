import { CircleMinus, CirclePlus, ScrollText } from "lucide-react";
import { useTranslation } from "react-i18next";
import { IconButton } from "@/ui/components/button/IconButton";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { HoldingRowMenu } from "./HoldingRowMenu";
import { type HoldingRowActionHandlers, useHoldingRowActions } from "./useHoldingRowActions";

interface HoldingRowActionsProps {
  row: HoldingRowViewModel;
  accountId: string;
  handlers: HoldingRowActionHandlers;
  /** Nothing is recorded here (an archived account, the demo): no action that records. */
  readOnly: boolean;
}

/** #1528 (the validated mock) — buy, sell and the transactions; the rest in a named list. */
export function HoldingRowActions({ row, accountId, handlers, readOnly }: HoldingRowActionsProps) {
  const { t } = useTranslation();
  const actions = useHoldingRowActions(row, accountId, handlers);
  return (
    <div className="flex gap-0.5">
      {!readOnly && (
        <>
          {/* TRX-041 — Buy modal from holding row */}
          <IconButton
            icon={<CirclePlus size={20} />}
            variant="gain"
            size="xs"
            shape="round"
            tooltip
            id={`action-buy-${row.assetId}`}
            aria-label={t("transaction.action_buy")}
            onClick={actions.handleBuy}
          />
          {/* SEL-010 — Sell button; disabled when asset is archived (SEL-037) */}
          <IconButton
            icon={<CircleMinus size={20} />}
            variant="loss"
            size="xs"
            shape="round"
            tooltip
            id={`action-sell-${row.assetId}`}
            aria-label={t("transaction.action_sell")}
            onClick={actions.handleSell}
            disabled={actions.isArchived}
          />
        </>
      )}
      <IconButton
        icon={<ScrollText size={16} />}
        size="xs"
        shape="round"
        tooltip
        id={`action-view-transactions-${row.assetId}`}
        aria-label={t("transaction.list_title")}
        onClick={actions.handleViewTransactions}
      />
      {!readOnly && <HoldingRowMenu row={row} handlers={handlers} actions={actions} />}
    </div>
  );
}
