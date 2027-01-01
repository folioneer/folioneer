import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { UnpricedAsset } from "@/bindings";
import type * as SettingsGateway from "@/features/settings/gateway";
import { useAppStore } from "@/lib/store";
import { Sidebar } from "./Sidebar";
import { UnpricedPricesModalMount } from "./UnpricedPricesModalMount";

const YAHOO = "yahoo_finance";
const gateway = vi.hoisted(() => ({ fetchAllAssetPrices: vi.fn() }));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
  useRouterState: () => "/accounts",
  useSearch: () => ({ modal: "settings", settingsSection: "prices" }),
}));
vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() } }));
vi.mock("./SidebarVersion", () => ({ SidebarVersion: () => null }));
vi.mock("./useProfileList", () => ({ useProfileList: () => ({ list: null, error: null }) }));
vi.mock("@/features/settings/gateway", async (original) => ({
  ...(await original<typeof SettingsGateway>()),
  getPriceProviderChoice: async () => ({ chosen: null, offered: [YAHOO] }),
  setPriceProviderChoice: async () => ({
    status: "ok",
    data: { chosen: YAHOO, offered: [YAHOO] },
  }),
  fetchAllAssetPrices: gateway.fetchAllAssetPrices,
}));

const before = useAppStore.getState();
afterEach(() => useAppStore.setState(before));

// The two dialogs have one height in the stack: the last in the page is the one seen.
it("#1603 lists the assets left without a price above Settings, where the source was chosen", async () => {
  const fund = { asset_id: "fund", name: "Fund 2030", reference: "F30" } as UnpricedAsset;
  gateway.fetchAllAssetPrices.mockImplementation(async () => {
    useAppStore.setState({ unpricedAssets: [fund] });
    return { status: "ok", data: null };
  });
  useAppStore.setState({ refreshExternalProvider: async () => {} });
  render(
    <>
      <Sidebar isOpen toggleDrawer={vi.fn()} />
      <UnpricedPricesModalMount />
    </>,
  );

  fireEvent.change(await screen.findByLabelText("settings.price_provider_label"), {
    target: { value: YAHOO },
  });
  fireEvent.click(document.getElementById("settings-price-provider-understood") as HTMLElement);

  await screen.findByText("Fund 2030");
  const missing = document.getElementById("unpriced-prices-modal") as HTMLElement;
  const settings = document.getElementById("settings-dialog") as HTMLElement;
  expect(settings.compareDocumentPosition(missing)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
});
