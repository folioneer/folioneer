import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CurrencyRate } from "@/bindings";
import i18n from "@/i18n/config";
import { Snackbar } from "@/ui/components/snackbar/Snackbar";
import { useSnackbarStore } from "@/ui/components/snackbar/snackbarStore";
import * as gateway from "../gateway";
import { RecordRateModal } from "./RecordRateModal";

vi.mock("../gateway");

const recorded: CurrencyRate = {
  from_currency: "USD",
  to_currency: "EUR",
  date: "2026-06-01",
  rate: 920_000,
  source: "Manual",
};

/** The form beside the application's snackbar, in the application's own words. */
function show(initialRate?: CurrencyRate) {
  render(
    <>
      <RecordRateModal
        isOpen
        fromCurrency="USD"
        toCurrency="EUR"
        initialRate={initialRate}
        onClose={vi.fn()}
        onSuccess={vi.fn()}
      />
      <Snackbar />
    </>,
  );
}

describe("RecordRateModal — what the snackbar says (FXR-028)", () => {
  beforeEach(async () => {
    await i18n.changeLanguage("fr");
  });
  afterEach(() => useSnackbarStore.getState().hide());

  it("says a recorded rate in a sentence of the user's language (FXR-028)", async () => {
    vi.mocked(gateway.recordCurrencyRate).mockResolvedValue({ status: "ok", data: recorded });
    show();

    fireEvent.change(screen.getByTestId("record-rate-date"), { target: { value: "01/06/2026" } });
    await userEvent.type(screen.getByTestId("record-rate-rate"), "0,92");
    await userEvent.click(screen.getByTestId("record-rate-submit"));

    expect(await screen.findByText("Taux enregistré.")).toBeInTheDocument();
  });

  it("says a corrected rate in its own sentence (FXR-028)", async () => {
    vi.mocked(gateway.updateCurrencyRate).mockResolvedValue({ status: "ok", data: null });
    show(recorded);

    await userEvent.click(screen.getByTestId("record-rate-submit"));

    expect(await screen.findByText("Taux mis à jour.")).toBeInTheDocument();
  });
});
