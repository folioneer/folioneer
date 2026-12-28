import { useTranslation } from "react-i18next";
import { ActionMenu, type ActionMenuItem } from "@/ui/components/menu/ActionMenu";
import { formatIsoDateMedium } from "@/ui/format/date";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import type { HoldingRowActionHandlers, useHoldingRowActions } from "./useHoldingRowActions";

interface HoldingRowMenuProps {
  row: HoldingRowViewModel;
  handlers: HoldingRowActionHandlers;
  actions: ReturnType<typeof useHoldingRowActions>;
}

/**
 * #1528 (the validated mock) — a holding's other actions, each by its name: the usual ones,
 * the rarer in a folded group, and first what a split the account has not recorded asks.
 */
export function HoldingRowMenu({ row, handlers, actions }: HoldingRowMenuProps) {
  const { t, i18n } = useTranslation();
  const { onSplit, onSplitMark } = handlers;
  const { isArchived } = actions;
  const id = row.assetId;

  /** An action the row offers only when it holds. */
  const offered = (when: unknown, item: ActionMenuItem) => (when ? [item] : []);

  const usual = [
    // DIV-013 — the paying asset is this holding's, and can still be changed in the form.
    ...offered(handlers.onDividend, {
      id: `action-dividend-${id}`,
      label: t("holding_menu.dividend"),
      onSelect: actions.handleDividend,
    }),
    // TRF-050 — while another account exists; as the rarer ones, not for an archived asset.
    ...offered(handlers.onTransfer && !isArchived && actions.hasOtherAccount, {
      id: `action-transfer-${id}`,
      label: t("holding_menu.transfer"),
      onSelect: actions.handleTransfer,
    }),
    // MKT-070 — the asset's prices, in one place.
    ...offered(row.canEnterPrice, {
      id: `action-price-history-${id}`,
      label: t("holding_menu.prices"),
      onSelect: actions.handlePriceHistory,
    }),
    // FEE-011 — the holding's recurring management fees.
    ...offered(handlers.onManageFee, {
      id: `action-manage-fee-${id}`,
      label: t("holding_menu.management_fees"),
      onSelect: actions.handleManageFee,
    }),
  ];
  const rarer = [
    // SPL-061
    ...offered(onSplit && !isArchived, {
      id: `action-split-${id}`,
      label: t("transaction.action_split"),
      onSelect: actions.handleSplit,
    }),
    ...offered(handlers.onShareExchange && !isArchived, {
      id: `action-share-exchange-${id}`,
      label: t("share_exchange.action"),
      onSelect: actions.handleShareExchange,
    }),
    // FRA-010
    ...offered(handlers.onFraction && !isArchived, {
      id: `action-fraction-${id}`,
      label: t("fraction.action"),
      onSelect: actions.handleFraction,
    }),
    // WOF-050
    ...offered(handlers.onWriteOff && !isArchived, {
      id: `action-write-off-${id}`,
      label: t("transaction.action_write_off"),
      onSelect: actions.handleWriteOff,
    }),
    // #515's mock — on an account under FIFO
    ...offered(handlers.onLots, {
      id: `action-lots-${id}`,
      label: t("lots.action"),
      onSelect: actions.handleLots,
    }),
  ];
  // MKT-233, MKT-235 — the split form filled with the reported split, or the mark that says it
  // is handled. Nothing is recorded by itself.
  const notices = row.unrecordedSplits.map(({ date, new: received, old }) => ({
    id: `holding-unrecorded-split-label-${id}-${date}`,
    text: t("mkt.unrecorded_split.row_label", {
      new: received,
      old,
      date: formatIsoDateMedium(date, i18n.language),
    }),
    answers: [
      ...offered(onSplit && !isArchived, {
        id: `action-record-unrecorded-split-${id}-${date}`,
        label: t("mkt.unrecorded_split.action_record"),
        onSelect: () => onSplit?.(id, { date, new: received, old }),
      }),
      ...offered(onSplitMark && !isArchived, {
        id: `action-dismiss-unrecorded-split-${id}-${date}`,
        label: t("mkt.unrecorded_split.action_mark"),
        onSelect: () => onSplitMark?.(id, date),
      }),
    ],
  }));

  return (
    <ActionMenu
      id={`action-more-${id}`}
      label={t("holding_menu.button")}
      notices={notices}
      items={usual}
      more={{ label: t("holding_menu.other_operations"), items: rarer }}
    />
  );
}
