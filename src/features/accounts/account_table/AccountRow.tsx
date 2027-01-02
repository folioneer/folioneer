import { ChevronRight, Edit2, GripVertical } from "lucide-react";
import type { KeyboardEvent, PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import type { AccountSummary } from "@/bindings";
import { microToFormatted } from "@/lib/microUnits";
import { IconButton } from "@/ui/components/button/IconButton";
import { ActionMenu } from "@/ui/components/menu/ActionMenu";
import {
  formatAccountRowTotalUnrealizedPnl,
  formatAccountRowYtdPerformancePct,
} from "../shared/presenter";
import { ACCOUNT_CELL, ACCOUNT_ROW } from "./rowStyles";

interface AccountRowProps {
  account: AccountSummary & { bank_name: string };
  /** ACC-046 — its wrapper's name; null without one. */
  wrapper: string | null;
  /** DEM-020 — no action on the row. */
  readOnly: boolean;
  /** Its deletion summary is being read. */
  isDeleteOpening: boolean;
  /** ACC-007 — it is being dragged. */
  isDragged: boolean;
  /** ACC-007 — the side a dragged account would land on; none when it lands elsewhere. */
  landing: "above" | "below" | null;
  /** ACC-007 — starts a drag by the handle; none where the accounts are not moved. */
  onHandlePress: ((id: string, e: PointerEvent<HTMLElement>) => void) | null;
  onOpen: (accountId: string) => void;
  onKeyDown: (e: KeyboardEvent, accountId: string) => void;
  onEdit: (account: AccountSummary) => void;
  onDelete: (account: AccountSummary) => void;
  onArchive: (account: AccountSummary) => void;
  onUnarchive: (account: AccountSummary) => void;
}

/** The line that shows where a dragged account lands. */
const LANDING = {
  above: "[&>td]:border-t-2 [&>td]:border-m3-primary",
  below: "[&>td]:border-b-2 [&>td]:border-m3-primary",
};

/** A row of the accounts table. */
export function AccountRow({
  account,
  wrapper,
  readOnly,
  isDeleteOpening,
  isDragged,
  landing,
  onHandlePress,
  onOpen,
  onKeyDown,
  onEdit,
  onDelete,
  onArchive,
  onUnarchive,
}: AccountRowProps) {
  const { t } = useTranslation();
  return (
    <tr
      id={`account-row-${account.id}`}
      data-drag-id={account.id}
      className={`${ACCOUNT_ROW} cursor-pointer group hover:bg-m3-primary/5 ${account.archived || isDragged ? "opacity-50" : ""} ${landing ? LANDING[landing] : ""}`}
      tabIndex={0}
      aria-label={t("account.open_account", { name: account.name })}
      aria-keyshortcuts={onHandlePress ? "Alt+ArrowUp Alt+ArrowDown" : undefined}
      onClick={(e) => {
        // A button's click, or one in the list it opens (outside the row), is not the row's.
        const clicked = e.target as Element;
        if (e.currentTarget.contains(clicked) && !clicked.closest("button")) onOpen(account.id);
      }}
      onKeyDown={(e) => onKeyDown(e, account.id)}
    >
      {!readOnly && (
        // #1634 (the validated mock) — the actions first.
        <td className={ACCOUNT_CELL}>
          <div className="flex items-center gap-0.5">
            {onHandlePress && (
              // The keyboard moves the row itself (Alt and an arrow).
              <span
                id={`account-handle-${account.id}`}
                aria-hidden="true"
                className="mr-1 cursor-grab touch-none select-none text-m3-on-surface-variant"
                onPointerDown={(e) => onHandlePress(account.id, e)}
              >
                <GripVertical size={16} />
              </span>
            )}
            <IconButton
              icon={<Edit2 size={16} />}
              size="xs"
              shape="round"
              tooltip
              id={`action-edit-account-${account.id}`}
              aria-label={t("action.edit")}
              // ACC-061 — an archived account is neither edited nor deleted.
              disabled={account.archived}
              onClick={() => onEdit(account)}
            />
            <ActionMenu
              id={`action-menu-account-${account.id}`}
              label={t("account.other_actions")}
              items={[
                account.archived
                  ? {
                      id: `action-unarchive-account-${account.id}`,
                      label: t("account.action_unarchive"),
                      onSelect: () => onUnarchive(account),
                    }
                  : {
                      id: `action-archive-account-${account.id}`,
                      label: t("account.action_archive"),
                      onSelect: () => onArchive(account),
                    },
                {
                  id: `action-delete-account-${account.id}`,
                  label: t("action.delete"),
                  disabled: isDeleteOpening || account.archived,
                  onSelect: () => onDelete(account),
                },
              ]}
            />
          </div>
        </td>
      )}
      <td id={`account-name-${account.id}`} className={ACCOUNT_CELL}>
        <div className="flex items-center gap-2">
          <span className="font-medium text-m3-on-surface">{account.name}</span>
          {account.archived && (
            <span
              id={`account-archived-${account.id}`}
              className="m3-chip-outline py-0.5 text-xs text-m3-on-surface-variant"
            >
              {t("account.badge_archived")}
            </span>
          )}
          <ChevronRight
            size={14}
            className="text-m3-primary opacity-0 group-hover:opacity-100 transition-opacity"
          />
        </div>
      </td>
      {/* ACC-026 — bank name from the account catalog; "—" when unset */}
      <td id={`account-bank-name-${account.id}`} className={ACCOUNT_CELL}>
        <span
          className={account.bank_name === "" ? "text-m3-on-surface-variant" : "text-m3-on-surface"}
        >
          {account.bank_name === "" ? "—" : account.bank_name}
        </span>
      </td>
      {/* ACC-046 — the account's wrapper; "—" without one */}
      <td id={`account-wrapper-${account.id}`} className={ACCOUNT_CELL}>
        {wrapper === null ? (
          <span className="text-m3-on-surface-variant">—</span>
        ) : (
          <span className="text-m3-on-surface">{wrapper}</span>
        )}
      </td>
      {/* ACC-050 — whose name the account is in; "—" without one */}
      <td id={`account-holder-${account.id}`} className={ACCOUNT_CELL}>
        {account.holder ?? <span className="text-m3-on-surface-variant">—</span>}
      </td>
      <td className={`${ACCOUNT_CELL} text-right tabular-nums`}>
        <span className="font-medium text-m3-on-surface">
          {microToFormatted(account.total_global_value, 2)}
        </span>
        <span className="ml-1 text-xs text-m3-on-surface-variant">{account.currency}</span>
      </td>
      {/* ACC-023 — account-wide unrealized P&L */}
      <td
        id={`account-unrealized-pnl-${account.id}`}
        className={`${ACCOUNT_CELL} text-right tabular-nums`}
      >
        <span
          className={
            account.total_unrealized_pnl == null || account.total_unrealized_pnl === 0
              ? "text-m3-on-surface-variant"
              : account.total_unrealized_pnl < 0
                ? "text-m3-loss"
                : "text-m3-gain"
          }
        >
          {formatAccountRowTotalUnrealizedPnl(account.total_unrealized_pnl)}
        </span>
      </td>
      {/* ACC-024 — year-to-date performance */}
      <td
        id={`account-ytd-pct-${account.id}`}
        className={`${ACCOUNT_CELL} text-right tabular-nums`}
      >
        <span
          className={
            account.ytd_performance_pct == null || account.ytd_performance_pct === 0
              ? "text-m3-on-surface-variant"
              : account.ytd_performance_pct < 0
                ? "text-m3-loss"
                : "text-m3-gain"
          }
        >
          {formatAccountRowYtdPerformancePct(account.ytd_performance_pct)}
        </span>
      </td>
    </tr>
  );
}
