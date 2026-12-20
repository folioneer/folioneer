import { Archive, ArchiveRestore, Bot, ChevronRight, Edit2, Trash2 } from "lucide-react";
import type { KeyboardEvent, MouseEvent } from "react";
import { useTranslation } from "react-i18next";
import type { AccountSummary, AgentRecording } from "@/bindings";
import { microToFormatted } from "@/lib/microUnits";
import { IconButton } from "@/ui/components/button/IconButton";
import { formatIsoDateTime } from "@/ui/format/date";
import {
  formatAccountRowTotalUnrealizedPnl,
  formatAccountRowYtdPerformancePct,
} from "../shared/presenter";

interface AccountRowProps {
  account: AccountSummary & { bank_name: string };
  /** ACC-046 — its wrapper's name; null without one. */
  wrapper: string | null;
  /** DEM-020 — no action on the row. */
  readOnly: boolean;
  /** Its deletion summary is being read. */
  isDeleteOpening: boolean;
  onOpen: (accountId: string) => void;
  onKeyDown: (e: KeyboardEvent, accountId: string) => void;
  onEdit: (e: MouseEvent, account: AccountSummary) => void;
  onDelete: (e: MouseEvent, id: string, name: string) => void;
  onArchive: (e: MouseEvent, account: AccountSummary) => void;
  onUnarchive: (e: MouseEvent, account: AccountSummary) => void;
}

/** A row of the accounts table. */
export function AccountRow({
  account,
  wrapper,
  readOnly,
  isDeleteOpening,
  onOpen,
  onKeyDown,
  onEdit,
  onDelete,
  onArchive,
  onUnarchive,
}: AccountRowProps) {
  const { t, i18n } = useTranslation();
  const createdByHint = (createdBy: AgentRecording) =>
    t("account.created_by_agent", {
      agent: createdBy.agent,
      when: formatIsoDateTime(createdBy.session_started_at, i18n.language),
    });
  return (
    <tr
      id={`account-row-${account.id}`}
      className={`m3-tr cursor-pointer group hover:bg-m3-primary/5 ${account.archived ? "opacity-50" : ""}`}
      tabIndex={0}
      aria-label={t("account.open_account", { name: account.name })}
      onClick={() => onOpen(account.id)}
      onKeyDown={(e) => onKeyDown(e, account.id)}
    >
      <td className="m3-td">
        <div className="flex items-center gap-2">
          <span className="font-medium text-m3-on-surface">{account.name}</span>
          {account.archived && (
            <span
              id={`account-archived-${account.id}`}
              className="m3-chip-outline text-xs text-m3-on-surface-variant"
            >
              {t("account.badge_archived")}
            </span>
          )}
          {/* AGT-069 — an agent created this account on this computer */}
          {account.created_by && (
            <span
              id={`account-created-by-${account.id}`}
              role="img"
              title={createdByHint(account.created_by)}
              aria-label={createdByHint(account.created_by)}
              className="inline-flex shrink-0 text-m3-on-surface-variant"
            >
              <Bot size={14} aria-hidden="true" />
            </span>
          )}
          <ChevronRight
            size={14}
            className="text-m3-primary opacity-0 group-hover:opacity-100 transition-opacity"
          />
        </div>
      </td>
      {/* ACC-026 — bank name from the account catalog; "—" when unset */}
      <td id={`account-bank-name-${account.id}`} className="m3-td">
        <span
          className={account.bank_name === "" ? "text-m3-on-surface-variant" : "text-m3-on-surface"}
        >
          {account.bank_name === "" ? "—" : account.bank_name}
        </span>
      </td>
      {/* ACC-046 — the account's wrapper; "—" without one */}
      <td id={`account-wrapper-${account.id}`} className="m3-td">
        {wrapper === null ? (
          <span className="text-m3-on-surface-variant">—</span>
        ) : (
          <span className="text-m3-on-surface">{wrapper}</span>
        )}
      </td>
      {/* ACC-050 — whose name the account is in; "—" without one */}
      <td id={`account-holder-${account.id}`} className="m3-td">
        {account.holder ?? <span className="text-m3-on-surface-variant">—</span>}
      </td>
      <td className="m3-td text-right tabular-nums">
        <span className="font-medium text-m3-on-surface">
          {microToFormatted(account.total_global_value, 2)}
        </span>
        <span className="ml-1 text-xs text-m3-on-surface-variant">{account.currency}</span>
      </td>
      {/* ACC-023 — account-wide unrealized P&L */}
      <td id={`account-unrealized-pnl-${account.id}`} className="m3-td text-right tabular-nums">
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
      <td id={`account-ytd-pct-${account.id}`} className="m3-td text-right tabular-nums">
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
      {!readOnly && (
        <td className="m3-td text-right">
          <div className="flex items-center justify-end gap-1">
            <IconButton
              icon={<Edit2 size={16} />}
              variant="ghost"
              id={`action-edit-account-${account.id}`}
              aria-label={t("action.edit")}
              // ACC-061 — an archived account is neither edited nor deleted.
              disabled={account.archived}
              onClick={(e) => onEdit(e, account)}
            />
            {account.archived ? (
              <IconButton
                icon={<ArchiveRestore size={16} />}
                variant="ghost"
                id={`action-unarchive-account-${account.id}`}
                aria-label={t("account.action_unarchive")}
                title={t("account.action_unarchive")}
                onClick={(e) => onUnarchive(e, account)}
              />
            ) : (
              <IconButton
                icon={<Archive size={16} />}
                variant="ghost"
                id={`action-archive-account-${account.id}`}
                aria-label={t("account.action_archive")}
                title={t("account.action_archive")}
                onClick={(e) => onArchive(e, account)}
              />
            )}
            <IconButton
              icon={<Trash2 size={16} />}
              variant="danger"
              id={`action-delete-account-${account.id}`}
              aria-label={t("action.delete")}
              disabled={isDeleteOpening || account.archived}
              onClick={(e) => onDelete(e, account.id, account.name)}
            />
          </div>
        </td>
      )}
    </tr>
  );
}
