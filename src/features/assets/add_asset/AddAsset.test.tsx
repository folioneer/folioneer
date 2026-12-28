import { fireEvent, render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AddAssetModal } from "./AddAsset";

vi.mock("../gateway", () => ({
  assetGateway: { getSupportedExchanges: async () => [] },
}));
vi.mock("../useAssets", () => ({ useAssets: () => ({ addAsset: vi.fn(), assets: [] }) }));

const PREFILL = {
  name: "Ardent",
  reference: "ARD",
  isin: "FR0000000010",
  currency: "EUR",
  asset_class: "Stocks",
  exchange: null,
} as const;

describe("AddAssetModal", () => {
  // AST-008 — the asset is sent only once its name, its reference and its currency are filled.
  it.each(["add-asset-name", "add-asset-reference", "add-asset-currency"])(
    "cannot be sent while %s is empty",
    (field) => {
      render(
        <AddAssetModal
          isOpen
          kind="Listed"
          prefill={PREFILL}
          onKindChange={vi.fn()}
          onClose={vi.fn()}
        />,
      );
      const send = document.querySelector<HTMLButtonElement>('button[form="add-asset-form"]');
      expect(send).toBeEnabled();

      const input = document.getElementById(field) as HTMLInputElement;
      fireEvent.change(input, { target: { value: " " } });

      expect(send).toBeDisabled();
    },
  );
});
