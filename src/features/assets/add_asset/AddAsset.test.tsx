import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AssetError } from "@/bindings";
import { AddAssetModal } from "./AddAsset";

const createAsset = vi.fn();

vi.mock("../gateway", () => ({
  assetGateway: {
    getSupportedExchanges: async () => [],
    createAsset: (dto: unknown) => createAsset(dto),
  },
}));

const PREFILL = {
  name: "Ardent",
  reference: "",
  isin: null,
  currency: "EUR",
  asset_class: "Stocks",
  exchange: null,
} as const;

const field = (id: string) => document.getElementById(id) as HTMLInputElement;
const send = () =>
  document.querySelector<HTMLButtonElement>('button[form="add-asset-form"]') as HTMLButtonElement;

const refuse = (error: AssetError) => createAsset.mockResolvedValue({ status: "error", error });

const open = () =>
  render(
    <AddAssetModal
      isOpen
      kind="Listed"
      prefill={PREFILL}
      onKindChange={vi.fn()}
      onClose={vi.fn()}
    />,
  );

describe("AddAssetModal", () => {
  beforeEach(() => {
    createAsset.mockReset();
  });

  // AST-S8 — the form is sent incomplete, and says at once every field to correct.
  it("ast_s8 says under each field what to correct, and drops it once typed in", async () => {
    refuse({
      code: "AssetInvalid",
      reasons: [{ code: "ReferenceEmpty" }, { code: "IsinRequired" }],
    });
    open();
    expect(send()).toBeEnabled();

    fireEvent.submit(field("add-asset-form"));

    await waitFor(() =>
      expect(field("add-asset-reference-error")).toHaveTextContent(
        "asset.field_error.ReferenceEmpty.Listed",
      ),
    );
    expect(field("add-asset-isin-error")).toHaveTextContent("asset.field_error.IsinRequired");
    expect(send()).toBeEnabled();
    expect(field("add-asset-name")).toHaveValue("Ardent");
    expect(field("add-asset-currency")).toHaveValue("EUR");

    fireEvent.change(field("add-asset-reference"), { target: { value: "ARD" } });
    expect(field("add-asset-reference-error")).toBeNull();
    expect(field("add-asset-isin-error")).toBeInTheDocument();
  });

  it("ast_014 says a refusal about no field beside the actions", async () => {
    refuse({ code: "AssetAlreadyExists", existing_id: "a1", existing_name: "Ardent" });
    open();
    fireEvent.submit(field("add-asset-form"));
    expect(await screen.findByRole("alert")).toHaveAttribute("id", "add-asset-error");
  });
});
