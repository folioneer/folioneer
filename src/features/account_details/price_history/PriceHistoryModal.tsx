import { CalendarSync, Plus } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AssetPrice } from "@/bindings";
import { logger } from "@/lib/logger";
import { formatPrice } from "@/lib/shownFigures";
import { Button } from "@/ui/components/button/Button";
import { ConfirmationDialog } from "@/ui/components/modal/Dialog";
import { ListModal } from "@/ui/components/modal/ListModal";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { formatIsoDateNumeric } from "@/ui/format/date";
import { PriceModal } from "../account_details_view/PriceModal";
import type { PriceableAsset, PricedAsset } from "../shared/types";
import { EditPriceForm } from "./EditPriceForm";
import { PriceHistoryTable } from "./PriceHistoryTable";
import { PriceSourceChoice } from "./PriceSourceChoice";
import { usePriceHistory } from "./usePriceHistory";

interface PriceHistoryModalProps {
  isOpen: boolean;
  onClose: () => void;
  asset: PricedAsset;
  /** The account that actively holds the asset; null where none gives it (MKT-075A). */
  accountId: string | null;
  /** That account's active non-cash holdings, selectable when adding a price (MKT-011). */
  priceableAssets: PriceableAsset[];
  /** MKT-156 — price fetched or typed by hand; absent when nothing can be fetched (MKT-212). */
  onTogglePriceRefreshBlocked?: (assetId: string, currentlyBlocked: boolean) => void;
  /** MKT-190 — fills the history over the period held; absent when nothing can be fetched. */
  onBackfillPriceHistory?: (assetId: string) => Promise<void>;
  /** MKT-190 — true while this asset's history is filled. */
  isBackfilling?: boolean;
}

export function PriceHistoryModal({
  isOpen,
  onClose,
  asset,
  accountId,
  priceableAssets,
  onTogglePriceRefreshBlocked,
  onBackfillPriceHistory,
  isBackfilling = false,
}: PriceHistoryModalProps) {
  const { t, i18n } = useTranslation();
  const showSnackbar = useSnackbar();
  const {
    prices,
    isLoading,
    fetchError,
    deleteError,
    deletingDate,
    confirmDelete,
    refetch,
    reload,
  } = usePriceHistory({ assetId: asset.assetId });

  const [editTarget, setEditTarget] = useState<AssetPrice | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<AssetPrice | null>(null);
  const [showAddPrice, setShowAddPrice] = useState(false);

  useEffect(() => {
    logger.info("[PriceHistoryModal] mounted", { assetId: asset.assetId });
  }, [asset.assetId]);

  // MKT-075 — "Add price" re-uses the existing PriceModal; refetch on success
  const handleAddPriceSuccess = useCallback(() => {
    setShowAddPrice(false);
    refetch();
  }, [refetch]);

  // MKT-190 — the prices written show once the history is filled.
  const handleBackfill = useCallback(async () => {
    await onBackfillPriceHistory?.(asset.assetId);
    refetch();
  }, [onBackfillPriceHistory, asset.assetId, refetch]);

  // MKT-086 — snackbar + refetch after successful edit
  const handleEditSuccess = useCallback(() => {
    setEditTarget(null);
    refetch();
    showSnackbar(t("price_history.edit_success"));
  }, [refetch, showSnackbar, t]);

  // MKT-093 — only dismiss dialog when delete succeeded; keep open on failure so user can retry
  // MKT-092 — snackbar on successful delete
  const handleDeleteConfirm = useCallback(async () => {
    if (!deleteTarget) return;
    const ok = await confirmDelete(deleteTarget.date);
    // MKT-096 — refused, the confirmation closes too: the banner is on the list behind it.
    setDeleteTarget(null);
    if (ok) showSnackbar(t("price_history.delete_success"));
  }, [deleteTarget, confirmDelete, showSnackbar, t]);

  if (editTarget) {
    return (
      <EditPriceForm
        isOpen={isOpen}
        assetId={asset.assetId}
        assetName={asset.assetName}
        assetCurrency={asset.assetCurrency}
        target={editTarget}
        onSuccess={handleEditSuccess}
        onBack={() => setEditTarget(null)}
        onClose={onClose}
      />
    );
  }

  return (
    <>
      <ListModal
        isOpen={isOpen}
        onClose={onClose}
        title={`${t("price_history.title")} — ${asset.assetName}`}
        maxWidth="max-w-2xl"
        footer={
          // MKT-075, MKT-070A — "Add price", but for an archived asset
          (onBackfillPriceHistory || !asset.isArchived) && (
            <div className="flex flex-wrap justify-end gap-2">
              {onBackfillPriceHistory && (
                <Button
                  id="price-history-backfill"
                  variant="secondary"
                  size="sm"
                  icon={<CalendarSync size={14} />}
                  onClick={handleBackfill}
                  loading={isBackfilling}
                >
                  {t("mkt.backfill.action")}
                </Button>
              )}
              {!asset.isArchived && (
                <Button
                  id="price-history-add"
                  variant="primary"
                  size="sm"
                  icon={<Plus size={14} />}
                  onClick={() => setShowAddPrice(true)}
                >
                  {t("price_history.add_price")}
                </Button>
              )}
            </div>
          )
        }
      >
        {onTogglePriceRefreshBlocked && (
          <PriceSourceChoice assetId={asset.assetId} onToggle={onTogglePriceRefreshBlocked} />
        )}
        {/* MKT-096 */}
        {deleteError && (
          <p
            id="price-history-delete-error"
            role="alert"
            className="mb-3 rounded-xl bg-m3-error-container px-4 py-3 text-sm text-m3-on-error-container"
          >
            {t("price_history.delete_error")}
          </p>
        )}
        {isLoading ? (
          <div className="animate-pulse space-y-2 p-2">
            {[1, 2, 3].map((i) => (
              <div key={i} className="h-8 bg-m3-surface-variant rounded" />
            ))}
          </div>
        ) : fetchError ? (
          /* MKT-074 — inline error with retry affordance */
          <div className="flex flex-col items-center gap-3 py-4">
            <p role="alert" className="text-sm text-m3-error">
              {t("price_history.fetch_error")}
            </p>
            <Button id="price-history-retry" variant="secondary" size="sm" onClick={reload}>
              {t("action.retry")}
            </Button>
          </div>
        ) : prices.length === 0 ? (
          /* MKT-073 — empty state with "Add price" CTA */
          <div className="flex flex-col items-center gap-3 py-4">
            <p className="text-sm text-m3-on-surface-variant italic">{t("price_history.empty")}</p>
            {!asset.isArchived && (
              <Button
                id="price-history-empty-add"
                variant="primary"
                size="sm"
                icon={<Plus size={14} />}
                onClick={() => setShowAddPrice(true)}
              >
                {t("price_history.add_price")}
              </Button>
            )}
          </div>
        ) : (
          <PriceHistoryTable
            prices={prices}
            currency={asset.assetCurrency}
            actions={
              asset.isArchived
                ? null
                : { onEdit: setEditTarget, onDelete: setDeleteTarget, deletingDate }
            }
          />
        )}
      </ListModal>

      {/* MKT-075 — "Add price" modal (same form as MKT-020–MKT-029) */}
      {showAddPrice && (
        <PriceModal
          isOpen
          onClose={() => setShowAddPrice(false)}
          assets={priceableAssets}
          initialAssetId={asset.assetId}
          accountId={accountId}
          onSubmitSuccess={handleAddPriceSuccess}
          onRecorded={(recordedAssetId) => {
            // Only the displayed asset's history needs refreshing; a price for a
            // switched-to asset shows on its own history (MKT-014).
            if (recordedAssetId === asset.assetId) refetch();
          }}
        />
      )}

      {/* MKT-089/093 — Delete confirmation */}
      {deleteTarget && (
        <ConfirmationDialog
          confirmId="price-history-delete-confirm"
          isOpen
          onCancel={() => setDeleteTarget(null)}
          onConfirm={handleDeleteConfirm}
          title={t("price_history.delete_confirm_title")}
          message={t("price_history.delete_confirm_message", {
            date: formatIsoDateNumeric(deleteTarget.date, i18n.language),
            price: `${formatPrice(deleteTarget.price)} ${asset.assetCurrency}`,
          })}
          busy={deletingDate !== null}
          confirmLabel={t("action.delete")}
          cancelLabel={t("action.cancel")}
          variant="danger"
        />
      )}
    </>
  );
}
