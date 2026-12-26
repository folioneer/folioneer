import { useTranslation } from "react-i18next";
import { CompactSelect } from "@/ui/components/field/CompactSelect";
import type { AssetScopeOption } from "./presenter";

interface AssetScopeSelectProps {
  id: string;
  /** The assets held, or the whole catalog's when no account is chosen. */
  options: AssetScopeOption[];
  /** The assets the chosen account no longer holds, in a group of their own (#1245). */
  closedOptions: AssetScopeOption[];
  /** The scoped asset, or null for all assets. */
  value: string | null;
  onChange: (assetId: string | null) => void;
}

/** PRF-080 / PRF-082 — the asset a performance is read for; "All assets" is the whole scope. */
export function AssetScopeSelect({
  id,
  options,
  closedOptions,
  value,
  onChange,
}: AssetScopeSelectProps) {
  const { t } = useTranslation();
  const listed = (assets: AssetScopeOption[]) =>
    assets.map((asset) => ({ label: asset.assetName, value: asset.assetId }));

  return (
    <div>
      <CompactSelect
        id={id}
        label={t("account_performance.asset_selector_label")}
        value={value ?? ""}
        options={[
          { label: t("account_performance.asset_selector_all"), value: "" },
          ...listed(options),
        ]}
        group={{
          label: t("account_performance.asset_selector_closed"),
          options: listed(closedOptions),
        }}
        onChange={(chosen) => onChange(chosen === "" ? null : chosen)}
      />
    </div>
  );
}
