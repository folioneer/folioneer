import { Archive, ArchiveRestore, Edit2, LineChart } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { Asset, AssetListLine, OtherListing } from "@/bindings";
import { formatPrice } from "@/lib/shownFigures";
import { IconButton } from "@/ui/components/button/IconButton";
import { WarningChip } from "@/ui/components/chip/WarningChip";
import { HoverDetail } from "@/ui/components/hover/HoverDetail";
import { FigureCurrency } from "@/ui/components/quantity/FigureCurrency";
import { formatStalenessLabel } from "@/ui/format/staleness";
import { formatAssetClass, presentHeld, presentOtherListings } from "../shared/presenter";

const CELL = "m3-td !px-3 !py-1 whitespace-nowrap";
const FIGURE_CELL = `${CELL} text-right tabular-nums`;
const PRICE_AGE = { today: "mkt.staleness_today", daysAgo: "mkt.staleness_days_ago" };

interface AssetRowProps {
  asset: Asset;
  /** AST-045 — its last price and who holds it; undefined until they are read. */
  listing: AssetListLine | undefined;
  /** AST-039 — the other listings of its instrument. */
  otherListings: readonly OtherListing[];
  /** DEM-020 — no action on the row. */
  readOnly: boolean;
  isSelected: boolean;
  onSelect: (assetId: string) => void;
  onEdit: (assetId: string) => void;
  /** MKT-070 — opens its prices. */
  onPrices: (assetId: string) => void;
  onArchive: (asset: Asset) => void;
  onUnarchive: (asset: Asset) => void;
}

/** A row of the assets table: one line, its actions first (#1628, the validated mock). */
export function AssetRow({
  asset,
  listing,
  otherListings,
  readOnly,
  isSelected,
  onSelect,
  onEdit,
  onPrices,
  onArchive,
  onUnarchive,
}: AssetRowProps) {
  const { t } = useTranslation();
  // CSH-015 — cash is the application's: its row shows it and offers no action.
  const isCash = asset.kind === "Cash";
  const canEdit = !asset.is_archived && !isCash && !readOnly;
  const badge = asset.is_archived ? "asset.badge_archived" : isCash ? "asset.badge_managed" : null;
  const others = presentOtherListings(otherListings);
  const age = listing?.price_outdated
    ? formatStalenessLabel(listing.last_price_date, new Date(), PRICE_AGE)
    : null;
  const held = listing && presentHeld(listing, t);

  return (
    <tr
      id={`asset-row-${asset.id}`}
      tabIndex={0}
      aria-label={canEdit ? t("asset.open_edit", { name: asset.name }) : undefined}
      onClick={() => onSelect(asset.id)}
      onDoubleClick={() => {
        if (canEdit) onEdit(asset.id);
      }}
      onKeyDown={(e) => {
        // Enter/Space on an inner interactive element (action buttons)
        // bubbles up to the row — never treat it as a row action.
        if (e.defaultPrevented) return;
        if ((e.target as HTMLElement).closest("button, a, input, select, textarea")) return;
        if (e.key === "Enter") {
          e.preventDefault();
          if (canEdit) onEdit(asset.id);
        } else if (e.key === " ") {
          e.preventDefault();
          onSelect(asset.id);
        }
      }}
      className={`m3-tr !h-10 ${isSelected ? "m3-tr-selected" : ""} ${
        asset.is_archived ? "opacity-50" : ""
      }`}
    >
      {!readOnly && (
        <td className={CELL}>
          {!isCash && (
            <div className="flex items-center gap-0.5">
              <IconButton
                icon={<LineChart size={16} />}
                size="xs"
                shape="round"
                tooltip
                id={`action-prices-asset-${asset.id}`}
                aria-label={t("asset.action_prices")}
                onClick={(e) => {
                  e.stopPropagation();
                  onPrices(asset.id);
                }}
              />
              <IconButton
                icon={<Edit2 size={16} />}
                size="xs"
                shape="round"
                tooltip
                id={`action-edit-asset-${asset.id}`}
                disabled={asset.is_archived}
                aria-label={t("asset.action_edit")}
                onClick={(e) => {
                  e.stopPropagation();
                  onEdit(asset.id);
                }}
              />
              {asset.is_archived ? (
                <IconButton
                  icon={<ArchiveRestore size={16} />}
                  size="xs"
                  shape="round"
                  tooltip
                  id={`action-unarchive-asset-${asset.id}`}
                  aria-label={t("asset.action_unarchive")}
                  onClick={(e) => {
                    e.stopPropagation();
                    onUnarchive(asset);
                  }}
                />
              ) : (
                <IconButton
                  icon={<Archive size={16} />}
                  size="xs"
                  shape="round"
                  tooltip
                  id={`action-archive-asset-${asset.id}`}
                  aria-label={t("asset.action_archive")}
                  onClick={(e) => {
                    e.stopPropagation();
                    onArchive(asset);
                  }}
                />
              )}
            </div>
          )}
        </td>
      )}
      <td className={CELL}>
        <div className="flex items-center gap-2">
          <span className="font-medium text-m3-on-surface">{asset.name}</span>
          {badge && (
            <span id={`asset-badge-${asset.id}`} className="m3-chip-outline py-0.5 text-xs">
              {t(badge)}
            </span>
          )}
          {others && (
            <span id={`asset-also-held-${asset.id}`} title={others.hint} className="text-xs">
              {t("asset.also_held_as", { listings: others.shown })}
            </span>
          )}
        </div>
      </td>
      <td className={`${CELL} font-mono`}>{asset.reference}</td>
      <td className={CELL}>{formatAssetClass(asset.class, t)}</td>
      {/* AST-045 — the last price in the asset's currency, and whether it is outdated */}
      <td id={`asset-last-price-${asset.id}`} className={FIGURE_CELL}>
        {listing && (
          <div className="flex items-center justify-end gap-1.5">
            {age && (
              <WarningChip
                id={`asset-price-outdated-${asset.id}`}
                label={t("mkt.outdated.row_label", { age: t(age.key, age.params) })}
              />
            )}
            <span>
              {listing.last_price === null ? "—" : formatPrice(listing.last_price)}
              <FigureCurrency currency={asset.currency} />
            </span>
          </div>
        )}
      </td>
      {/* AST-045 — the quantity held; its accounts are read on hover */}
      <td id={`asset-quantity-${asset.id}`} className={FIGURE_CELL}>
        {held && (
          <HoverDetail id={`asset-held-in-${asset.id}`} detail={held.hint}>
            <span>{held.shown}</span>
          </HoverDetail>
        )}
      </td>
    </tr>
  );
}
