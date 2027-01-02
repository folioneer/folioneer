import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Asset, AssetListLine, OtherListing } from "@/bindings";
import { logger } from "@/lib/logger";
import { compareQuantities } from "@/lib/microUnits";
import { patchModalSearch } from "@/lib/modalSearch";
import { useAppStore } from "@/lib/store";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { sortedByName } from "@/ui/format/choiceOptions";
import { assetGateway } from "../gateway";
import { formatAssetClass } from "../shared/presenter";

export type SortConfig = {
  key: "name" | "reference" | "class" | "last_price" | "quantity";
  direction: "asc" | "desc";
};

/** AST-017 — by what the core told of them, an asset without the value last either way. */
function byFigure(
  assets: Asset[],
  listings: Record<string, AssetListLine>,
  { key, direction }: SortConfig,
): Asset[] {
  const sign = direction === "asc" ? 1 : -1;
  return assets.toSorted((a, b) => {
    const [one, other] = [listings[a.id], listings[b.id]];
    if (key === "quantity") {
      const [held, otherHeld] = [one?.quantity ?? null, other?.quantity ?? null];
      if (held === null || otherHeld === null)
        return Number(held === null) - Number(otherHeld === null);
      return sign * compareQuantities(held, otherHeld);
    }
    const [price, otherPrice] = [one?.last_price ?? null, other?.last_price ?? null];
    if (price === null || otherPrice === null)
      return Number(price === null) - Number(otherPrice === null);
    return sign * (price - otherPrice);
  });
}

export function useAssetTable(
  assets: Asset[],
  searchTerm: string,
  showArchived: boolean,
  heldOnly = false,
) {
  const navigate = useNavigate();
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const showSnackbar = useSnackbar();
  const [sortConfig, setSortConfig] = useState<SortConfig>({
    key: "name",
    direction: "asc",
  });

  // AST-039 — the other listings of each listed asset's instrument, as the core reports
  // them; read again whenever the assets change.
  const [otherListings, setOtherListings] = useState<Record<string, OtherListing[]>>({});
  useEffect(() => {
    if (assets.length === 0) {
      setOtherListings({});
      return;
    }
    let isCurrent = true;
    assetGateway
      .getOtherListings()
      .then((result) => {
        if (!isCurrent) return;
        if (result.status !== "ok") {
          setOtherListings({});
          showSnackbar(t(`error.${result.error.code}`), "error");
          return;
        }
        setOtherListings(
          Object.fromEntries(result.data.map((entry) => [entry.asset_id, entry.others])),
        );
      })
      .catch((e) => logger.error("[useAssetTable] other listings not read", { error: e }));
    return () => {
      isCurrent = false;
    };
  }, [assets, showSnackbar, t]);

  // AST-045 — each asset's last price and who holds it, null until they are read; read again
  // when the assets, a price, a transaction, an account or the profile in use changes.
  const [listings, setListings] = useState<Record<string, AssetListLine> | null>(null);
  const [listingsFailed, setListingsFailed] = useState(false);
  const lastRead = useRef(0);
  const readListings = useCallback(async () => {
    lastRead.current += 1;
    const read = lastRead.current;
    try {
      const result = await assetGateway.getAssetList();
      if (read !== lastRead.current) return;
      setListingsFailed(result.status === "error");
      if (result.status === "ok") {
        setListings(Object.fromEntries(result.data.map((told) => [told.asset_id, told])));
      }
    } catch (e) {
      logger.error("[useAssetTable] the prices and quantities were not read", { error: e });
      if (read === lastRead.current) setListingsFailed(true);
    }
  }, []);

  // biome-ignore lint/correctness/useExhaustiveDependencies: a change of the assets reads again.
  useEffect(() => {
    void readListings();
  }, [assets, readListings]);

  useEffect(() => {
    const unlisten = assetGateway.subscribeToEvents((type) => {
      // MKT-181 — while a price fetch runs, its end is awaited, not each price.
      if (type === "AssetPriceUpdated" && useAppStore.getState().priceFetch.active) return;
      if (
        type === "AssetPriceUpdated" ||
        type === "AssetPriceFetchCompleted" ||
        type === "TransactionUpdated" ||
        type === "AccountUpdated" ||
        type === "ProfileUpdated"
      ) {
        void readListings();
      }
    });
    return () => {
      lastRead.current += 1;
      void unlisten.then((stop) => stop());
    };
  }, [readListings]);

  const handleSort = (key: SortConfig["key"]) => {
    setSortConfig((prev) => ({
      key,
      direction: prev.key === key && prev.direction === "asc" ? "desc" : "asc",
    }));
  };

  // Opens the router-driven Edit Asset modal (shell-mounted) so it overlays in
  // the current route context without a cross-feature modal import.
  const openEditAsset = (assetId: string) => {
    patchModalSearch(navigate, { modal: "edit-asset", editAssetId: assetId });
  };

  // MKT-070 — the asset's prices, in the window the shell mounts.
  const openPrices = (assetId: string) => {
    patchModalSearch(navigate, { modal: "asset-prices", pricesAssetId: assetId });
  };

  const sortedAndFilteredAssets = useMemo(() => {
    // R7/R19: filter by archive state first
    const unarchived = showArchived ? assets : assets.filter((a) => !a.is_archived);
    // AST-046 — only the assets an account of the profile in use holds.
    const visibleAssets = heldOnly
      ? unarchived.filter((a) => (listings?.[a.id]?.quantity ?? null) !== null)
      : unarchived;

    // R16: fuzzy search applies only to currently displayed assets
    const filtered = visibleAssets.filter(
      (a) =>
        a.name.toLowerCase().includes(searchTerm.toLowerCase()) ||
        a.reference.toLowerCase().includes(searchTerm.toLowerCase()) ||
        formatAssetClass(a.class, t).toLowerCase().includes(searchTerm.toLowerCase()),
    );

    // AST-017 — in the alphabet of the window's language; equal values stay in the order of
    // names, whatever the direction.
    const byName = sortedByName(filtered, (a) => a.name, language);
    const { key } = sortConfig;
    if (key === "last_price" || key === "quantity") {
      return byFigure(byName, listings ?? {}, sortConfig);
    }
    const shownValue = (a: Asset) => (key === "class" ? formatAssetClass(a.class, t) : a[key]);
    return sortConfig.direction === "asc"
      ? sortedByName(byName, shownValue, language)
      : sortedByName(byName.reverse(), shownValue, language).reverse();
  }, [assets, searchTerm, showArchived, heldOnly, listings, sortConfig, t, language]);

  return {
    sortedAndFilteredAssets,
    otherListings,
    listings,
    listingsFailed,
    sortConfig,
    handleSort,
    openEditAsset,
    openPrices,
  };
}
