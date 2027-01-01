import { useNavigate } from "@tanstack/react-router";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Asset, OtherListing } from "@/bindings";
import { logger } from "@/lib/logger";
import { patchModalSearch } from "@/lib/modalSearch";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { sortedByName } from "@/ui/format/choiceOptions";
import { assetGateway } from "../gateway";
import { formatAssetClass } from "../shared/presenter";

export type SortConfig = {
  key: "name" | "reference" | "class" | "currency" | "risk_level";
  direction: "asc" | "desc";
};

export function useAssetTable(assets: Asset[], searchTerm: string, showArchived: boolean) {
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

  const sortedAndFilteredAssets = useMemo(() => {
    // R7/R19: filter by archive state first
    const visibleAssets = showArchived ? assets : assets.filter((a) => !a.is_archived);

    // R16: fuzzy search applies only to currently displayed assets
    const filtered = visibleAssets.filter(
      (a) =>
        a.name.toLowerCase().includes(searchTerm.toLowerCase()) ||
        a.reference.toLowerCase().includes(searchTerm.toLowerCase()) ||
        formatAssetClass(a.class, t).toLowerCase().includes(searchTerm.toLowerCase()),
    );

    // AST-017 — in the alphabet of the window's language; equal values stay in the order of
    // names, whatever the direction.
    const shownValue = (a: Asset) =>
      sortConfig.key === "class" ? formatAssetClass(a.class, t) : String(a[sortConfig.key]);
    const byName = sortedByName(filtered, (a) => a.name, language);
    return sortConfig.direction === "asc"
      ? sortedByName(byName, shownValue, language)
      : sortedByName(byName.reverse(), shownValue, language).reverse();
  }, [assets, searchTerm, showArchived, sortConfig, t, language]);

  return {
    sortedAndFilteredAssets,
    otherListings,
    sortConfig,
    handleSort,
    openEditAsset,
  };
}
