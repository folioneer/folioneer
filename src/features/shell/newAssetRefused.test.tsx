import { act, fireEvent, render, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { useAssetCreationRequest } from "@/lib/assetCreationRequest";
import { AssetCreationMount } from "./AssetCreationMount";

const { createAsset } = vi.hoisted(() => ({ createAsset: vi.fn() }));

vi.mock("@/features/assets/gateway", () => ({
  assetGateway: {
    createAsset,
    getSupportedExchanges: async () => [],
    proposeAssetReference: async () => "",
  },
}));

const field = (id: string) => document.getElementById(id) as HTMLInputElement;

// AST-S11 — an asset of an imported file, added as a listed one without its ISIN nor its ticker.
it("ast_s11 tells both fields and leaves the row waiting for its asset", async () => {
  createAsset.mockResolvedValue({
    status: "error",
    error: {
      code: "AssetInvalid",
      reasons: [{ code: "ReferenceEmpty" }, { code: "IsinRequired" }],
    },
  });
  const onCreated = vi.fn();
  const prefill = {
    name: "Cascade",
    reference: null,
    isin: null,
    currency: "EUR",
    asset_class: null,
    exchange: null,
  };
  render(<AssetCreationMount />);
  act(() => useAssetCreationRequest.getState().open({ prefill, onCreated }));
  fireEvent.click(field("add-asset-kind-Listed"));

  fireEvent.submit(field("add-asset-form"));

  await waitFor(() =>
    expect(field("add-asset-isin-error")).toHaveTextContent("asset.field_error.IsinRequired"),
  );
  expect(field("add-asset-reference-error")).toHaveTextContent(
    "asset.field_error.ReferenceEmpty.Listed",
  );
  expect(createAsset).toHaveBeenCalledWith(
    expect.objectContaining({ kind: "Listed", name: "Cascade" }),
  );
  expect(onCreated).not.toHaveBeenCalled();
  expect(useAssetCreationRequest.getState().request).not.toBeNull();
});
