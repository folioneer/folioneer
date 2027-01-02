import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import { FAB } from "@/ui/components/fab/FAB";
import { ManagerLayout } from "@/ui/components/layout/ManagerLayout";
import { AssetTable } from "./asset_table/AssetTable";
import { WebLookupModal } from "./web_lookup";

function ListToggle({
  id,
  label,
  checked,
  onChange,
}: {
  id: string;
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="flex items-center gap-2 text-sm text-m3-on-surface-variant cursor-pointer select-none shrink-0">
      <input
        id={id}
        type="checkbox"
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
        className="accent-m3-primary"
      />
      {label}
    </label>
  );
}

export function AssetManager() {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [showArchived, setShowArchived] = useState(false);
  const [heldOnly, setHeldOnly] = useState(false);
  const [isAddModalOpen, setIsAddModalOpen] = useState(false);

  useEffect(() => {
    logger.info("[AssetManager] mounted");
  }, []);

  const handleOpenAddModal = useCallback(() => setIsAddModalOpen(true), []);
  const demoOpen = useAppStore(selectDemoOpen);

  return (
    <>
      <ManagerLayout
        search={{
          id: "asset-search",
          term: query,
          onChange: setQuery,
          placeholder: t("asset.search_placeholder"),
        }}
        actions={
          <>
            <ListToggle
              id="only-held-assets"
              label={t("asset.toggle_held_only")}
              checked={heldOnly}
              onChange={setHeldOnly}
            />
            <ListToggle
              id="show-archived-assets"
              label={t("asset.toggle_show_archived")}
              checked={showArchived}
              onChange={setShowArchived}
            />
          </>
        }
        table={<AssetTable searchTerm={query} showArchived={showArchived} heldOnly={heldOnly} />}
      />
      {/* DEM-020 — nothing to add in the demo */}
      {!demoOpen && (
        <FAB id="fab-add-asset" onClick={handleOpenAddModal} label={t("asset.fab_label")} />
      )}
      {isAddModalOpen && <WebLookupModal isOpen onClose={() => setIsAddModalOpen(false)} />}
    </>
  );
}
