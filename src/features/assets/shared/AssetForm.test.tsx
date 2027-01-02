import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { AssetKind } from "@/bindings";
import { AssetForm } from "./AssetForm";

vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));
vi.mock("../gateway", () => ({
  assetGateway: { getSupportedExchanges: vi.fn().mockResolvedValue([]) },
}));

function renderForm(kind: AssetKind, isinError = false) {
  render(
    <AssetForm
      formData={{
        kind,
        name: "",
        isin: "",
        reference: "",
        currency: "EUR",
        class: "Stocks",
        risk_level: 3,
        exchange: null,
        interest_bearing: false,
      }}
      fieldErrors={isinError ? { isin: { key: "refused" } } : {}}
      handleChange={() => {}}
      onKindChange={() => {}}
      onExchangeChange={() => {}}
    />,
  );
}

describe("AssetForm — where the ISIN is read (#1670, the validated mock)", () => {
  it("says it under the ISIN, and to a screen reader on the field", () => {
    renderForm("Listed");
    expect(screen.getByLabelText("asset.form_isin_label")).toHaveAccessibleDescription(
      "asset.form_isin_hint",
    );
  });

  it("still says it once the ISIN is refused", () => {
    renderForm("Listed", true);
    expect(screen.getByLabelText("asset.form_isin_label")).toHaveAccessibleDescription(
      "refused asset.form_isin_hint",
    );
  });

  it("says nothing of it for an asset with no ISIN", () => {
    renderForm("Crypto");
    expect(screen.queryByText("asset.form_isin_hint")).toBeNull();
  });
});
