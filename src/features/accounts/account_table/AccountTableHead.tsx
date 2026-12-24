import type { KeyboardEvent, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { SortIcon } from "@/ui/components/SortIcon";
import type { SortConfig, useAccountSort } from "./useAccountSort";

interface SortableHeadingProps {
  id: string;
  sortKey: SortConfig["key"];
  sortConfig: SortConfig;
  onSort: (key: SortConfig["key"]) => void;
  onKeyDown: (e: KeyboardEvent) => void;
  /** Whether the column holds figures, aligned to the right. */
  numeric?: boolean;
  children: ReactNode;
}

function SortableHeading({
  id,
  sortKey,
  sortConfig,
  onSort,
  onKeyDown,
  numeric = false,
  children,
}: SortableHeadingProps) {
  const active = sortConfig.key === sortKey;
  const sorted = sortConfig.direction === "asc" ? "ascending" : "descending";
  return (
    <th
      id={id}
      className={`m3-th cursor-pointer${numeric ? " text-right" : ""}`}
      tabIndex={0}
      scope="col"
      aria-sort={active ? sorted : "none"}
      onClick={() => onSort(sortKey)}
      onKeyDown={onKeyDown}
    >
      <div className={`flex items-center${numeric ? " justify-end" : ""}`}>
        {children}
        <SortIcon active={active} direction={active ? sortConfig.direction : null} />
      </div>
    </th>
  );
}

interface AccountTableHeadProps {
  sort: ReturnType<typeof useAccountSort>;
  readOnly: boolean;
}

/** The headings of the accounts table; five of them sort it (ACC-008). */
export function AccountTableHead({ sort, readOnly }: AccountTableHeadProps) {
  const { t } = useTranslation();
  const shared = { sortConfig: sort.sortConfig, onSort: sort.handleSort };
  return (
    <thead className="sticky top-0 bg-m3-surface-container z-10">
      <tr>
        <SortableHeading
          {...shared}
          id="account-column-name"
          sortKey="name"
          onKeyDown={sort.handleNameKeyDown}
        >
          {t("account.column_name")}
        </SortableHeading>
        <SortableHeading
          {...shared}
          id="account-column-bank"
          sortKey="bank_name"
          onKeyDown={sort.handleBankNameKeyDown}
        >
          {t("account.column_bank_name")}
        </SortableHeading>
        <th className="m3-th" scope="col">
          {t("account.column_wrapper")}
        </th>
        <th className="m3-th" scope="col">
          {t("account.column_holder")}
        </th>
        <SortableHeading
          {...shared}
          id="account-column-global-value"
          sortKey="total_global_value"
          onKeyDown={sort.handleGlobalValueKeyDown}
          numeric
        >
          {t("account.column_global_value")}
        </SortableHeading>
        <SortableHeading
          {...shared}
          id="account-column-unrealized-pnl"
          sortKey="total_unrealized_pnl"
          onKeyDown={sort.handleUnrealizedPnlKeyDown}
          numeric
        >
          {t("account.column_unrealized_pnl")}
        </SortableHeading>
        <SortableHeading
          {...shared}
          id="account-column-ytd-pct"
          sortKey="ytd_performance_pct"
          onKeyDown={sort.handleYtdPctKeyDown}
          numeric
        >
          {t("account.column_ytd_performance")}
        </SortableHeading>
        {!readOnly && <th className="m3-th text-right">{t("account.column_actions")}</th>}
      </tr>
    </thead>
  );
}
