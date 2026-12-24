import { useNavigate } from "@tanstack/react-router";
import { TrendingUp } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { useOpenOnModalParam } from "@/lib/modalSearch";
import {
  getShowArchivedAccounts,
  setShowArchivedAccounts as persistShowArchived,
} from "@/lib/showArchivedAccountsStorage";
import {
  selectDemoOpen,
  selectHasExternalProvider,
  selectUnpricedModalOpen,
  useAppStore,
} from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { IconButton } from "@/ui/components/button/IconButton";
import { FAB } from "@/ui/components/fab/FAB";
import { CheckboxField } from "@/ui/components/field/CheckboxField";
import { ManagerLayout } from "@/ui/components/layout/ManagerLayout";
import { AccountTable } from "./account_table/AccountTable";
import { AddAccountModal } from "./add_account/AddAccountModal";
import { PriceMovementDialog } from "./price_movement/PriceMovementDialog";
import { usePriceMovementReport } from "./price_movement/usePriceMovementReport";
import { useRefreshGlobalPrices } from "./refresh_prices/useRefreshGlobalPrices";

export function AccountManager() {
  // PMV-013/016 — the report belongs to this mounted surface; navigating away discards it.
  const priceMovement = usePriceMovementReport();
  // PMV-018 — the same refresh can leave assets unpriced, which auto-opens the
  // manual-fill modal (MKT-172). That modal asks the user for something; this
  // dialog only tells them something, so it waits its turn rather than
  // stacking over it.
  const isUnpricedModalOpen = useAppStore(selectUnpricedModalOpen);
  // MKT-212 — without an External provider there is no global refresh to offer.
  const hasExternalProvider = useAppStore(selectHasExternalProvider);
  // DEM-020, DEM-021 — in the demo, nothing to add or refresh; DEM-016 — nor the report of a
  // refresh of the user's own prices that ends meanwhile.
  const demoOpen = useAppStore(selectDemoOpen);
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  // #1223 (the validated mock) — off at first, then as last chosen.
  const [showArchived, setShowArchived] = useState(getShowArchivedAccounts);
  const [isAddModalOpen, setIsAddModalOpen] = useState(false);
  // #1030 — "Create an account" from the first steps.
  useOpenOnModalParam("add-account", () => setIsAddModalOpen(true));
  const navigate = useNavigate();
  const { isPending: isRefreshPending, refresh: refreshPrices } = useRefreshGlobalPrices();
  const handleAccountClick = useCallback(
    (id: string) => navigate({ to: "/accounts/$accountId", params: { accountId: id } }),
    [navigate],
  );
  // MKT-209 — the account's page, on the holding.
  const handleHoldingOpen = useCallback(
    (accountId: string, holding: string) =>
      navigate({ to: "/accounts/$accountId", params: { accountId }, search: { holding } }),
    [navigate],
  );

  useEffect(() => {
    logger.info("[AccountManager] mounted");
  }, []);

  return (
    <>
      <ManagerLayout
        searchId="account-search"
        searchTerm={query}
        onSearchChange={setQuery}
        searchPlaceholder={t("account.search_placeholder")}
        searchExtra={
          <>
            <div className="shrink-0">
              <CheckboxField
                id="account-show-archived"
                label={t("account.toggle_show_archived")}
                checked={showArchived}
                onChange={(shown) => {
                  setShowArchived(shown);
                  persistShowArchived(shown);
                }}
              />
            </div>
            {/* GPF — entry point to the portfolio-wide performance page */}
            <IconButton
              id="accounts-performance"
              shape="square"
              size="sm"
              variant="tonal"
              icon={<TrendingUp size={16} />}
              onClick={() => void navigate({ to: "/performance" })}
              aria-label={t("account.action_global_performance")}
              title={t("account.action_global_performance")}
            />
            {hasExternalProvider && !demoOpen && (
              <Button
                id="account-manager-refresh-prices"
                variant="tonal"
                size="sm"
                loading={isRefreshPending}
                onClick={() => void refreshPrices()}
                aria-label={t("account.refresh_prices")}
              >
                {t("account.refresh_prices")}
              </Button>
            )}
          </>
        }
        table={
          <AccountTable
            searchTerm={query}
            showArchived={showArchived}
            onAccountClick={handleAccountClick}
            onHoldingOpen={handleHoldingOpen}
          />
        }
      />
      {/* R14 — FAB opens add modal */}
      {!demoOpen && (
        <FAB
          id="fab-add-account"
          onClick={() => setIsAddModalOpen(true)}
          label={t("account.fab_label")}
        />
      )}
      <AddAccountModal isOpen={isAddModalOpen} onClose={() => setIsAddModalOpen(false)} />
      {!demoOpen && priceMovement.report !== null && (
        <PriceMovementDialog
          report={priceMovement.report}
          isOpen={!isUnpricedModalOpen}
          onDismiss={priceMovement.dismiss}
        />
      )}
    </>
  );
}
