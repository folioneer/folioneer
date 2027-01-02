import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AssetPrice } from "@/bindings";
import { i18n } from "@/i18n";
import { useSnackbarStore } from "@/ui/components/snackbar/snackbarStore";
import { formatIsoDateNumeric } from "@/ui/format/date";
import { PriceHistoryModal } from "./PriceHistoryModal";

// Rendered with the real hooks and texts: what reaches the user is what is proven here.
const gateway = vi.hoisted(() => ({
  getAssetPrices: vi.fn(),
  updateAssetPrice: vi.fn(),
  deleteAssetPrice: vi.fn(),
  recordAssetPrice: vi.fn(),
}));
const catalog = vi.hoisted(() => ({ typedByHand: false }));

vi.mock("../gateway", () => ({
  accountDetailsGateway: gateway,
  useCachedAssets: () => [{ id: "asset-1", price_refresh_blocked: catalog.typedByHand }],
}));
vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

const ASSET = {
  assetId: "asset-1",
  assetName: "Invented Corp",
  assetCurrency: "EUR",
  isArchived: false,
};

const APRIL: AssetPrice = {
  asset_id: "asset-1",
  date: "2026-04-01",
  price: 100_500_000,
  source: "Manual",
};

const ok = (data: unknown) => ({ status: "ok", data });
const refused = (error: unknown) => ({ status: "error", error });

const element = (id: string) => {
  const found = document.getElementById(id);
  if (!found) throw new Error(`#${id} is not on the page`);
  return found as HTMLInputElement;
};

async function renderHistory(
  prices: AssetPrice[],
  fetching: Partial<ComponentProps<typeof PriceHistoryModal>> = {},
) {
  gateway.getAssetPrices.mockResolvedValue(ok(prices));
  render(
    <PriceHistoryModal
      isOpen
      onClose={vi.fn()}
      asset={ASSET}
      accountId="account-1"
      priceableAssets={[{ assetId: "asset-1", assetName: "Invented Corp", assetCurrency: "EUR" }]}
      {...fetching}
    />,
  );
  await waitFor(() => expect(document.querySelector(".animate-pulse")).toBeNull());
}

async function openEdit() {
  await renderHistory([APRIL]);
  fireEvent.click(element("price-history-edit-2026-04-01"));
}

/** A date as the user types it in the date field. */
const typed = (isoDate: string) => formatIsoDateNumeric(isoDate, "en");
const snackbar = () => useSnackbarStore.getState().message;

beforeEach(async () => {
  vi.clearAllMocks();
  catalog.typedByHand = false;
  useSnackbarStore.setState({ message: "", isVisible: false });
  await i18n.changeLanguage("en");
});

describe("PriceHistoryModal", () => {
  it("MKT-073 — says that no price is recorded, and offers to add the first", async () => {
    await renderHistory([]);

    expect(screen.getByText("No prices recorded")).toBeInTheDocument();
    fireEvent.click(element("price-history-empty-add"));
    expect(element("price-modal")).toBeInTheDocument();
  });

  it("MKT-075 — a price added from the history shows in it", async () => {
    await renderHistory([APRIL]);
    gateway.recordAssetPrice.mockResolvedValue(ok(null));
    gateway.getAssetPrices.mockResolvedValue(ok([{ ...APRIL, date: "2026-04-02" }, APRIL]));

    fireEvent.click(element("price-history-add"));
    fireEvent.change(element("price-modal-date"), { target: { value: typed("2026-04-02") } });
    fireEvent.change(element("price-modal-price"), { target: { value: "101" } });
    fireEvent.click(element("price-modal-submit"));

    await waitFor(() => expect(element("price-history-edit-2026-04-02")).toBeInTheDocument());
    expect(document.getElementById("price-modal")).toBeNull();
  });

  it("MKT-088, MKT-089, MKT-092 — a price is deleted once the dialog that names it is confirmed", async () => {
    await renderHistory([APRIL]);
    gateway.deleteAssetPrice.mockResolvedValue(ok(null));
    gateway.getAssetPrices.mockResolvedValue(ok([]));

    fireEvent.click(element("price-history-delete-2026-04-01"));
    const message = screen.getByText(/^Delete the price of /);
    expect(message).toHaveTextContent("100.50");
    expect(message).toHaveTextContent("EUR");
    expect(message).toHaveTextContent("2026");
    expect(gateway.deleteAssetPrice).not.toHaveBeenCalled();

    fireEvent.click(element("price-history-delete-confirm"));
    expect(await screen.findByText("No prices recorded")).toBeInTheDocument();
    expect(gateway.deleteAssetPrice).toHaveBeenCalledWith("asset-1", "2026-04-01");
    expect(snackbar()).toBe("Price removed");
  });
});

// #1528 (the validated mock) — an asset's prices in one place (MKT-070).
describe("PriceHistoryModal, where prices are fetched", () => {
  const choice = () => element("price-history-fetch-automatically");

  it.each([
    ["fetched", false],
    ["typed by hand", true],
  ])("mkt_156 — a price %s says so, and the choice can change", async (_, typedByHand) => {
    catalog.typedByHand = typedByHand;
    const onTogglePriceRefreshBlocked = vi.fn();
    await renderHistory([APRIL], { onTogglePriceRefreshBlocked });
    expect(choice().checked).toBe(!typedByHand);
    fireEvent.click(choice());
    expect(onTogglePriceRefreshBlocked).toHaveBeenCalledWith("asset-1", typedByHand);
  });

  it("mkt_190 — stays offered for a price typed by hand, whose refusal says why", async () => {
    catalog.typedByHand = true;
    await renderHistory([APRIL], { onBackfillPriceHistory: vi.fn() });
    expect(element("price-history-backfill")).toBeEnabled();
  });

  it("mkt_190 — the prices filled in show in the list", async () => {
    const onBackfillPriceHistory = vi.fn(async () => {
      gateway.getAssetPrices.mockResolvedValue(ok([APRIL, { ...APRIL, date: "2026-03-31" }]));
    });
    await renderHistory([APRIL], { onBackfillPriceHistory });
    fireEvent.click(element("price-history-backfill"));
    expect(onBackfillPriceHistory).toHaveBeenCalledWith("asset-1");
    await waitFor(() => expect(element("price-history-edit-2026-03-31")).toBeInTheDocument());
  });

  it("mkt_198 — is not asked for twice, and turns, while it runs", async () => {
    await renderHistory([APRIL], { onBackfillPriceHistory: vi.fn(), isBackfilling: true });
    expect(element("price-history-backfill")).toBeDisabled();
    expect(element("price-history-backfill").querySelector(".animate-spin")).not.toBeNull();
  });

  it("mkt_212 — neither shows where nothing can be fetched", async () => {
    await renderHistory([APRIL]);
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(document.getElementById("price-history-backfill")).toBeNull();
  });
});

// MKT-070A — read, never changed; where the price comes from can still be chosen.
describe("PriceHistoryModal, for an archived asset", () => {
  const archived = { asset: { ...ASSET, isArchived: true } };

  it("mkt_s19 shows the prices, and offers to record, correct or delete none", async () => {
    await renderHistory([APRIL], archived);
    expect(screen.getByText("100.50")).toBeInTheDocument();
    for (const id of ["add", "edit-2026-04-01", "delete-2026-04-01"]) {
      expect(document.getElementById(`price-history-${id}`)).toBeNull();
    }
  });

  it("offers no first price either", async () => {
    await renderHistory([], archived);
    expect(screen.getByText("No prices recorded")).toBeInTheDocument();
    expect(document.getElementById("price-history-empty-add")).toBeNull();
  });

  it("mkt_s20 keeps the choice of a price typed by hand", async () => {
    const onTogglePriceRefreshBlocked = vi.fn();
    await renderHistory([APRIL], { ...archived, onTogglePriceRefreshBlocked });
    fireEvent.click(element("price-history-fetch-automatically"));
    expect(onTogglePriceRefreshBlocked).toHaveBeenCalledWith("asset-1", false);
  });
});

describe("PriceHistoryModal, while a price is being deleted", () => {
  it("MKT-093 — a second confirmation is not possible", async () => {
    await renderHistory([APRIL]);
    gateway.deleteAssetPrice.mockReturnValue(new Promise(() => {}));
    fireEvent.click(element("price-history-delete-2026-04-01"));
    fireEvent.click(element("price-history-delete-confirm"));

    await waitFor(() => expect(element("price-history-delete-confirm")).toBeDisabled());
    expect(gateway.deleteAssetPrice).toHaveBeenCalledTimes(1);
  });

  it("MKT-096 — a delete that fails says so on the list, the price there to be deleted again", async () => {
    await renderHistory([APRIL]);
    gateway.deleteAssetPrice.mockRejectedValue(new Error("no answer"));
    fireEvent.click(element("price-history-delete-2026-04-01"));
    fireEvent.click(element("price-history-delete-confirm"));

    expect(await screen.findByRole("alert")).toHaveAttribute("id", "price-history-delete-error");
    expect(document.getElementById("price-history-delete-confirm")).toBeNull();
    expect(element("price-history-delete-2026-04-01")).toBeEnabled();
  });
});

describe("EditPriceForm, opened from a row", () => {
  it("MKT-080, MKT-081 — holds the row's date and price", async () => {
    await openEdit();

    expect(element("edit-price-asset")).toHaveValue("Invented Corp");
    expect(element("edit-price-asset")).toHaveAttribute("readonly");
    expect(element("edit-price-date")).toHaveValue(typed("2026-04-01"));
    expect(screen.getByLabelText(/Price \(EUR\)/).getAttribute("value")).toMatch(/^100\.5/);
  });

  it("MKT-086 — closes on a success, the list read again and the change confirmed", async () => {
    await openEdit();
    gateway.updateAssetPrice.mockResolvedValue(ok(null));
    fireEvent.change(element("edit-price-price"), { target: { value: "120" } });
    fireEvent.submit(element("edit-price-form"));

    await waitFor(() => expect(document.getElementById("edit-price-modal")).toBeNull());
    expect(gateway.getAssetPrices.mock.calls.length).toBeGreaterThan(1);
    expect(snackbar()).toBe("Price updated");
  });

  it("MKT-087 — a refused edit stays open and shows its reason, in the user's language", async () => {
    await i18n.changeLanguage("fr");
    await openEdit();
    gateway.updateAssetPrice.mockResolvedValue(
      refused({ code: "PriceNotFound", asset_id: "asset-1", date: "2026-04-01" }),
    );
    fireEvent.submit(element("edit-price-form"));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "L'enregistrement de prix est introuvable.",
    );

    fireEvent.change(element("edit-price-price"), { target: { value: "120" } });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("MKT-082 — an invalid price or date says so under its field, and cannot be saved", async () => {
    await openEdit();
    const save = screen.getByRole("button", { name: "Save" });
    expect(save).toBeEnabled();

    fireEvent.change(element("edit-price-price"), { target: { value: "0" } });
    expect(element("edit-price-price-error")).toHaveTextContent("Price must be greater than zero");
    expect(save).toBeDisabled();

    fireEvent.change(element("edit-price-price"), { target: { value: "100" } });
    fireEvent.change(element("edit-price-date"), { target: { value: typed("2099-12-31") } });
    expect(document.getElementById("edit-price-price-error")).toBeNull();
    expect(element("edit-price-date-error")).toHaveTextContent("Date cannot be in the future");
    expect(save).toBeDisabled();
  });
});
