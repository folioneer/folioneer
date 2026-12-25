import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ReturnOfCapitalModal } from "./ReturnOfCapitalModal";

const { mockRecord } = vi.hoisted(() => ({ mockRecord: vi.fn() }));

// Only the gateway is replaced: the form, its hook and its fields are the real ones.
vi.mock("./gateway", () => ({
  returnOfCapitalGateway: { recordReturnOfCapital: mockRecord },
}));
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({ useSnackbar: () => vi.fn() }));
vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() } }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, string>) =>
      vars?.currency ? `${key}:${vars.currency}` : key,
    i18n: { language: "en" },
  }),
}));

const heldAssets = [
  { assetId: "a-ardent", assetName: "Ardent Industries", assetCurrency: "EUR" },
  { assetId: "a-cascade", assetName: "Cascade Robotics", assetCurrency: "USD" },
];
const onSubmitSuccess = vi.fn();
const PROPS = {
  onClose: vi.fn(),
  accountId: "acc-1",
  accountCurrency: "EUR",
  heldAssets,
  onSubmitSuccess,
  onRecorded: vi.fn(),
};

const field = (id: string) => document.querySelector(`#${id}`);
const choose = async (asset: string) => {
  const user = userEvent.setup();
  await user.click(screen.getByLabelText("return_of_capital.form_asset_label"));
  await user.click(await screen.findByRole("option", { name: asset }));
};
const type = (id: string, value: string) =>
  fireEvent.change(field(id) as HTMLElement, { target: { value } });

describe("ReturnOfCapitalModal (#554's mock)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.setItem("last_operation_date_acc-1", "2026-05-12");
    mockRecord.mockResolvedValue({ status: "ok", data: null });
  });

  it("says what a return of capital is, and waits for an asset and an amount", () => {
    render(<ReturnOfCapitalModal {...PROPS} />);
    expect(field("return-of-capital-explanation")).toHaveTextContent(
      "return_of_capital.form_explanation",
    );
    expect(field("return-of-capital-record")).toBeDisabled();
    expect(field("return-of-capital-add-another")).toBeDisabled();
  });

  // ROC-S1 — within one currency: neither the switch nor the rate, the amount in euros.
  it("asks no rate for an asset in the account's currency, and records it", async () => {
    render(<ReturnOfCapitalModal {...PROPS} />);
    await choose("Ardent Industries");
    type("return-of-capital-amount", "30");

    expect(field("return-of-capital-account-currency-mode")).toBeNull();
    expect(field("return-of-capital-exchange-rate")).toBeNull();
    expect(screen.getByLabelText("return_of_capital.form_amount_label (EUR)")).toBeInTheDocument();

    fireEvent.submit(field("return-of-capital-form") as HTMLElement);
    await waitFor(() => expect(onSubmitSuccess).toHaveBeenCalledTimes(1));
    expect(mockRecord).toHaveBeenCalledWith(
      expect.objectContaining({ asset_id: "a-ardent", amount_micros: 30_000_000 }),
    );
  });

  // ROC-S7 — between two currencies: the rate, and the switch that takes it away.
  it("asks the rate for an asset in dollars, until the amount is the account's", async () => {
    render(<ReturnOfCapitalModal {...PROPS} />);
    await choose("Cascade Robotics");
    type("return-of-capital-amount", "45");

    expect(screen.getByLabelText("return_of_capital.form_amount_label (USD)")).toBeInTheDocument();
    expect(field("return-of-capital-exchange-rate")).toBeInTheDocument();
    // No rate yet: nothing to record.
    expect(field("return-of-capital-record")).toBeDisabled();

    fireEvent.click(field("return-of-capital-account-currency-mode") as HTMLElement);
    expect(field("return-of-capital-exchange-rate")).toBeNull();
    expect(screen.getByLabelText("return_of_capital.form_amount_label (EUR)")).toBeInTheDocument();
    expect(field("return-of-capital-record")).toBeEnabled();
  });

  // ROC-S6 — the core's refusal under the fields, the form still open with what was typed.
  it("says a refusal under the fields and stays open", async () => {
    mockRecord.mockResolvedValue({
      status: "error",
      error: { code: "ReturnOfCapitalBeforeHolding" },
    });
    render(<ReturnOfCapitalModal {...PROPS} />);
    await choose("Ardent Industries");
    type("return-of-capital-amount", "500");
    fireEvent.submit(field("return-of-capital-form") as HTMLElement);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "return_of_capital.error_not_held_on_date",
    );
    expect(onSubmitSuccess).not.toHaveBeenCalled();
    expect(field("return-of-capital-amount")).toHaveValue("500");
  });
});
