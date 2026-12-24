import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ShareExchangeHolding } from "./ShareExchangeHolding";
import type { ShareExchangeTarget } from "./useShareExchange";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, string>) =>
      vars ? `${key} ${JSON.stringify(vars)}` : key,
  }),
}));

const target: ShareExchangeTarget = {
  assetId: "asset-alp",
  assetName: "Alpha Industries",
  assetReference: "ALP",
  assetCurrency: "EUR",
  heldQuantity: "120",
  averagePriceMicro: 45_200_000,
  accountName: "Broker A",
  accountCurrency: "EUR",
};

describe("ShareExchangeHolding", () => {
  // SHX-030 — an exchange that gives up shares shows their average price.
  it("shows what is held at its average price", () => {
    render(<ShareExchangeHolding target={target} heldQuantity="120" />);
    expect(screen.getByText(/transfer\.holding_line/)).toHaveTextContent(/"price":"45[.,]20"/);
  });

  // SHX-030A, #1410 — a spin-off corrected has no average price: the line leaves it out.
  it("shows what is held alone when there is no average price", () => {
    render(
      <ShareExchangeHolding target={{ ...target, averagePriceMicro: null }} heldQuantity="120" />,
    );
    const line = screen.getByText(/share_exchange\.holding_without_price/);
    expect(line).toHaveTextContent('"quantity":"120"');
    expect(line).toHaveTextContent('"account":"Broker A"');
    expect(line).not.toHaveTextContent('price":');
  });
});
