import { Coins, FileUp, Gift, Percent, PlusCircle, Sprout, Undo2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { IconButton } from "@/ui/components/button/IconButton";
import type { useAccountDetailsView } from "./useAccountDetailsView";

interface HeaderRecordActionsProps {
  view: ReturnType<typeof useAccountDetailsView>;
}

/**
 * #864's mock — the header's record actions, big square buttons. Cash Deposit/Withdraw
 * are NOT here — they live on the always-present cash row (CSH-019).
 */
export function HeaderRecordActions({ view }: HeaderRecordActionsProps) {
  const { t } = useTranslation();
  return (
    <>
      {/* #864's mock — Open balance ("Add a position") */}
      <IconButton
        id="add-menu-open-balance"
        shape="square"
        size="lg"
        variant="tonal"
        icon={<PlusCircle size={20} />}
        onClick={view.headerForms.handleOpenBalanceOpen}
        aria-label={t("account_details.action_open_balance")}
        title={t("account_details.action_open_balance")}
      />
      {/* IMP — Import a file into this account */}
      <IconButton
        id="add-menu-import"
        shape="square"
        size="lg"
        variant="tonal"
        icon={<FileUp size={20} />}
        onClick={view.headerForms.handleImportOpen}
        aria-label={t("account_details.action_import")}
        title={t("account_details.action_import")}
      />
      {/* #864's mock — Record dividend */}
      <IconButton
        id="add-menu-dividend"
        shape="square"
        size="lg"
        variant="tonal"
        icon={<Coins size={20} />}
        onClick={view.handleDividendOpen}
        aria-label={t("account_details.action_record_dividend")}
        title={t("account_details.action_record_dividend")}
      />
      {/* #554's mock — Record a return of capital */}
      <IconButton
        id="add-menu-return-of-capital"
        shape="square"
        size="lg"
        variant="tonal"
        icon={<Undo2 size={20} />}
        onClick={view.handleReturnOfCapitalOpen}
        aria-label={t("account_details.action_record_return_of_capital")}
        title={t("account_details.action_record_return_of_capital")}
      />
      {/* #864's mock — Record free shares */}
      <IconButton
        id="add-menu-free-shares"
        shape="square"
        size="lg"
        variant="tonal"
        icon={<Gift size={20} />}
        onClick={view.headerForms.handleFreeSharesOpen}
        aria-label={t("account_details.action_record_free_shares")}
        title={t("account_details.action_record_free_shares")}
      />
      {/* #864's mock — Record one-off management fee; hidden when the
            account has the mechanism disabled (FEE-076) */}
      {view.managementFeesEnabled && (
        <IconButton
          id="add-menu-management-fee"
          shape="square"
          size="lg"
          variant="tonal"
          icon={<Percent size={20} />}
          onClick={view.headerForms.handleManagementFeeOpen}
          aria-label={t("account_details.action_record_management_fee")}
          title={t("account_details.action_record_management_fee")}
        />
      )}
      {/* #864's mock — Record interest; NOT gated by the management-fees
            account parameter (INT-050) */}
      <IconButton
        id="add-menu-interest"
        shape="square"
        size="lg"
        variant="tonal"
        icon={<Sprout size={20} />}
        onClick={view.headerForms.handleInterestOpen}
        aria-label={t("account_details.action_record_interest")}
        title={t("account_details.action_record_interest")}
      />
    </>
  );
}
