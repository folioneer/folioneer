import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import { Button } from "@/ui/components/button/Button";
import { SortButton } from "@/ui/components/button/SortButton";
import { ConfirmationDialog } from "@/ui/components/modal/Dialog";
import type { I18nMessage } from "@/ui/format/i18n";
import { useAssets } from "../useAssets";
import { AssetRow } from "./AssetRow";
import { type SortConfig, useAssetTable } from "./useAssetTable";

const ARIA_SORT = { asc: "ascending", desc: "descending" } as const;

/** AST-007 — every column but the actions gives an order. */
const COLUMNS: { key: SortConfig["key"]; label: string; isFigure: boolean }[] = [
  { key: "name", label: "asset.column_name", isFigure: false },
  { key: "reference", label: "asset.column_reference", isFigure: false },
  { key: "class", label: "asset.column_class", isFigure: false },
  { key: "last_price", label: "asset.column_last_price", isFigure: true },
  { key: "quantity", label: "asset.column_quantity", isFigure: true },
];

interface AssetTableProps {
  searchTerm: string;
  showArchived: boolean;
  /** AST-046 — only the assets an account of the profile in use holds. */
  heldOnly: boolean;
}

export function AssetTable({ searchTerm, showArchived, heldOnly }: AssetTableProps) {
  const { t } = useTranslation();
  // DEM-020 — in the demo, no row offers an edit or an archiving.
  const readOnly = useAppStore(selectDemoOpen);
  const columns = readOnly ? 5 : 6;
  const { archiveAsset, unarchiveAsset, assets, loading, fetchError, fetchAssets } = useAssets();
  const [selectedAssetId, setSelectedAssetId] = useState<string | null>(null);

  useEffect(() => {
    logger.info("[AssetTable] mounted");
  }, []);

  const {
    sortedAndFilteredAssets,
    otherListings,
    listings,
    listingsFailed,
    sortConfig,
    handleSort,
    openEditAsset,
    openPrices,
  } = useAssetTable(assets, searchTerm, showArchived, heldOnly);

  // Archive state
  const [isArchiveDialogOpen, setIsArchiveDialogOpen] = useState(false);
  const [assetToArchive, setAssetToArchive] = useState<{
    id: string;
    name: string;
  } | null>(null);

  // Unarchive state
  const [isUnarchiveDialogOpen, setIsUnarchiveDialogOpen] = useState(false);
  const [assetToUnarchive, setAssetToUnarchive] = useState<{
    id: string;
    name: string;
  } | null>(null);

  // AST-014 — a refused archive or unarchive is told inside its dialog, which stays open.
  const [dialogError, setDialogError] = useState<I18nMessage | null>(null);

  const closeArchiveDialog = () => {
    setIsArchiveDialogOpen(false);
    setAssetToArchive(null);
    setDialogError(null);
  };

  const closeUnarchiveDialog = () => {
    setIsUnarchiveDialogOpen(false);
    setAssetToUnarchive(null);
    setDialogError(null);
  };

  const handleArchiveConfirm = async () => {
    if (!assetToArchive) return;
    setDialogError(null);
    const result = await archiveAsset(assetToArchive.id);
    if (result.error) setDialogError(result.error);
    else closeArchiveDialog();
  };

  const handleUnarchiveConfirm = async () => {
    if (!assetToUnarchive) return;
    setDialogError(null);
    const result = await unarchiveAsset(assetToUnarchive.id);
    if (result.error) setDialogError(result.error);
    else closeUnarchiveDialog();
  };

  const dialogErrorText = dialogError && t(dialogError.key, dialogError.vars);

  const emptyKey =
    searchTerm.trim().length > 0
      ? "asset.no_search_results"
      : heldOnly
        ? "asset.none_held"
        : "asset.empty";

  return (
    <div className="m3-table-container flex-1">
      <table className="w-full border-collapse">
        <thead className="sticky top-0 bg-m3-surface-container z-10">
          <tr>
            {!readOnly && <th className="m3-th !px-3 w-px">{t("asset.column_actions")}</th>}
            {COLUMNS.map(({ key, label, isFigure }) => {
              const direction = sortConfig.key === key ? sortConfig.direction : null;
              return (
                <th
                  key={key}
                  className="m3-th !px-3"
                  aria-sort={direction ? ARIA_SORT[direction] : "none"}
                >
                  <SortButton
                    id={`sort-assets-${key}`}
                    label={t(label)}
                    direction={direction}
                    onClick={() => handleSort(key)}
                    className={isFigure ? "justify-end" : ""}
                  />
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {loading || (heldOnly && listings === null && !listingsFailed) ? (
            <tr>
              <td colSpan={columns} className="m3-td text-center py-12">
                <span className="text-m3-on-surface-variant animate-pulse">
                  {t("asset.loading")}
                </span>
              </td>
            </tr>
          ) : fetchError || listingsFailed ? (
            // AST-015 — a failed read, the first one included, shows the error and its Retry
            <tr id="asset-table-error">
              <td colSpan={columns} className="m3-td text-center py-12">
                <div className="flex flex-col items-center gap-3">
                  <span className="text-m3-error text-sm">{t("asset.error_load")}</span>
                  <Button id="asset-retry" variant="outline" size="sm" onClick={fetchAssets}>
                    {t("action.retry")}
                  </Button>
                </div>
              </td>
            </tr>
          ) : assets.length === 0 ? (
            <tr>
              <td
                colSpan={columns}
                className="m3-td text-center py-12 text-m3-on-surface-variant italic"
              >
                {t("asset.empty")}
              </td>
            </tr>
          ) : sortedAndFilteredAssets.length === 0 ? (
            <tr>
              <td
                colSpan={columns}
                className="m3-td text-center py-12 text-m3-on-surface-variant italic"
              >
                {t(emptyKey)}
              </td>
            </tr>
          ) : (
            sortedAndFilteredAssets.map((asset) => (
              <AssetRow
                key={asset.id}
                asset={asset}
                listing={listings?.[asset.id]}
                otherListings={otherListings[asset.id] ?? []}
                readOnly={readOnly}
                isSelected={selectedAssetId === asset.id}
                onSelect={setSelectedAssetId}
                onEdit={openEditAsset}
                onPrices={openPrices}
                onArchive={({ id, name }) => {
                  setAssetToArchive({ id, name });
                  setIsArchiveDialogOpen(true);
                }}
                onUnarchive={({ id, name }) => {
                  setAssetToUnarchive({ id, name });
                  setIsUnarchiveDialogOpen(true);
                }}
              />
            ))
          )}
        </tbody>
      </table>

      {/* AST-013 — archive confirmation; AST-014 — a refusal told inside it */}
      <ConfirmationDialog
        isOpen={isArchiveDialogOpen}
        onCancel={closeArchiveDialog}
        onConfirm={handleArchiveConfirm}
        title={t("asset.archive_confirm_title")}
        message={t("asset.archive_confirm_message")}
        confirmLabel={t("asset.action_archive")}
        cancelLabel={t("action.cancel")}
        variant="default"
        confirmId="confirm-archive-asset"
        error={dialogErrorText}
      />

      {/* AST-020 — unarchive confirmation; AST-014 — a refusal told inside it */}
      <ConfirmationDialog
        isOpen={isUnarchiveDialogOpen}
        onCancel={closeUnarchiveDialog}
        onConfirm={handleUnarchiveConfirm}
        title={t("asset.unarchive_confirm_title")}
        message={t("asset.unarchive_confirm_message")}
        confirmLabel={t("asset.action_unarchive")}
        cancelLabel={t("action.cancel")}
        variant="default"
        confirmId="confirm-unarchive-asset"
        error={dialogErrorText}
      />
    </div>
  );
}
