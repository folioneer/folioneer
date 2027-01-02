import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import type { CreateAssetDTO, UpdateAssetDTO } from "@/bindings";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import type { I18nMessage } from "@/ui/format/i18n";
import { assetGateway } from "./gateway";
import {
  type AssetRefusal,
  assetMutationErrorToI18n,
  assetRefusalToI18n,
} from "./shared/presenter";

const UNKNOWN_ERROR: I18nMessage = { key: "error.Unknown" };
const UNKNOWN_REFUSAL: AssetRefusal = { fields: {}, error: UNKNOWN_ERROR };

export function useAssets() {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const assets = useAppStore((state) => state.assets);
  const loading = useAppStore((state) => state.isLoadingAssets);
  const fetchError = useAppStore((state) => state.assetsError);
  const fetchAssets = useAppStore((state) => state.fetchAssets);

  const addAsset = useCallback(
    async (dto: CreateAssetDTO) => {
      try {
        const res = await assetGateway.createAsset(dto);
        if (res.status === "ok") {
          await fetchAssets();
          showSnackbar(t("asset.success_created"), "success");
          return { data: res.data, refusal: null };
        }
        // AST-034A — the core decides a kind left out; the asset forms always give one.
        return { data: null, refusal: assetRefusalToI18n(res.error, dto.kind ?? "Custom", assets) };
      } catch (e) {
        logger.error("Failed to add asset", { error: e });
        return { data: null, refusal: UNKNOWN_REFUSAL };
      }
    },
    [assets, fetchAssets, showSnackbar, t],
  );

  const updateAsset = useCallback(
    async (dto: UpdateAssetDTO) => {
      try {
        const res = await assetGateway.updateAsset(dto);
        if (res.status === "ok") {
          await fetchAssets();
          showSnackbar(t("asset.success_updated"), "success");
          return { data: res.data, refusal: null };
        }
        return { data: null, refusal: assetRefusalToI18n(res.error, dto.kind ?? "Custom", assets) };
      } catch (e) {
        logger.error("Failed to update asset", { error: e });
        return { data: null, refusal: UNKNOWN_REFUSAL };
      }
    },
    [assets, fetchAssets, showSnackbar, t],
  );

  const archiveAsset = useCallback(
    async (id: string) => {
      try {
        const res = await assetGateway.archiveAsset(id);
        if (res.status === "ok") {
          await fetchAssets();
          showSnackbar(t("asset.success_archived"), "success");
          return { error: null };
        }
        return { error: assetMutationErrorToI18n(res.error) };
      } catch (e) {
        logger.error("Failed to archive asset", { error: e });
        return { error: UNKNOWN_ERROR };
      }
    },
    [fetchAssets, showSnackbar, t],
  );

  const unarchiveAsset = useCallback(
    async (id: string) => {
      try {
        const res = await assetGateway.unarchiveAsset(id);
        if (res.status === "ok") {
          await fetchAssets();
          showSnackbar(t("asset.success_unarchived"), "success");
          return { error: null };
        }
        return { error: assetMutationErrorToI18n(res.error) };
      } catch (e) {
        logger.error("Failed to unarchive asset", { error: e });
        return { error: UNKNOWN_ERROR };
      }
    },
    [fetchAssets, showSnackbar, t],
  );

  const deleteAsset = useCallback(
    async (id: string) => {
      try {
        const res = await assetGateway.deleteAsset(id);
        if (res.status === "ok") {
          await fetchAssets();
          showSnackbar(t("asset.success_deleted"), "info");
          return { error: null };
        }
        return { error: assetMutationErrorToI18n(res.error) };
      } catch (e) {
        logger.error("Failed to delete asset", { error: e });
        return { error: UNKNOWN_ERROR };
      }
    },
    [fetchAssets, showSnackbar, t],
  );

  return {
    assets,
    loading,
    fetchError,
    addAsset,
    updateAsset,
    archiveAsset,
    unarchiveAsset,
    deleteAsset,
    fetchAssets,
  };
}
