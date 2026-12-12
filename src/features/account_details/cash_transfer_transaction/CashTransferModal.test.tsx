import { fireEvent, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CashTransferModal } from "./CashTransferModal";

const { mockUseCashTransfer } = vi.hoisted(() => ({ mockUseCashTransfer: vi.fn() }));

vi.mock("./useCashTransfer", () => ({
  useCashTransfer: (...args: unknown[]) => mockUseCashTransfer(...args),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() } }));

const target = { heldCash: "4250", accountName: "Broker A", accountCurrency: "EUR" };

const destinations = [
  { id: "acc-savings", name: "Savings plan", currency: "EUR" },
  { id: "acc-usd", name: "US broker", currency: "USD" },
];

const hookReturn = (over: Record<string, unknown> = {}) => ({
  formData: { date: "2026-06-22", toAccountId: "acc-savings", amount: "1000", rate: "", note: "" },
  destination: destinations[0],
  betweenCurrencies: false,
  storedRate: "loading",
  preview: { amount_received_micros: 1_000_000_000, exchange_rate: 1_000_000 },
  error: null,
  isSubmitting: false,
  isFormValid: true,
  handleChange: vi.fn(),
  handleSubmit: vi.fn((e: Event) => e.preventDefault()),
  ...over,
});

const renderModal = (editMode?: Parameters<typeof CashTransferModal>[0]["editMode"]) =>
  render(
    <CashTransferModal
      isOpen
      onClose={vi.fn()}
      accountId="acc-broker"
      target={target}
      destinations={destinations}
      onSubmitSuccess={vi.fn()}
      editMode={editMode}
    />,
  );

const text = (selector: string) => document.querySelector(selector)?.textContent;

describe("CashTransferModal (window.md § cash-transfer-form)", () => {
  beforeEach(() => {
    mockUseCashTransfer.mockReset();
  });

  // No account chosen: an empty choice first, no rate, nothing summed up, the save closed.
  it("offers the other accounts, none chosen by default", () => {
    mockUseCashTransfer.mockReturnValue(
      hookReturn({
        formData: { ...hookReturn().formData, toAccountId: "" },
        destination: null,
        preview: null,
        isFormValid: false,
      }),
    );
    renderModal();
    const options = [...document.querySelectorAll("#cash-transfer-to-account option")];
    expect(options.map((o) => o.getAttribute("value"))).toEqual(["", "acc-savings", "acc-usd"]);
    expect(document.querySelector("#cash-transfer-rate")).toBeNull();
    expect(document.querySelector("#cash-transfer-summary")).toBeNull();
    expect(document.querySelector("#cash-transfer-submit")).toBeDisabled();
  });

  // #1074 — the other accounts by name, case and accents ignored, whatever the order given.
  it("lists the other accounts by name", () => {
    mockUseCashTransfer.mockReturnValue(hookReturn());
    render(
      <CashTransferModal
        isOpen
        onClose={vi.fn()}
        accountId="acc-broker"
        target={target}
        destinations={[
          { id: "acc-ldds", name: "LDDS", currency: "EUR" },
          { id: "acc-epargne", name: "épargne", currency: "EUR" },
          { id: "acc-compte", name: "Compte", currency: "EUR" },
        ]}
        onSubmitSuccess={vi.fn()}
      />,
    );
    const options = [...document.querySelectorAll("#cash-transfer-to-account option")];
    expect(options.map((o) => o.getAttribute("value"))).toEqual([
      "acc-compte",
      "acc-epargne",
      "acc-ldds",
    ]);
  });

  // TRF-072B — within one currency the summary names no rate; between two it says what the
  // receiving account gets, and the line under the rate says where the rate comes from.
  it("sums up what the core previews, within one currency and between two", () => {
    mockUseCashTransfer.mockReturnValue(hookReturn());
    const one = renderModal();
    expect(text("#cash-transfer-summary")).toBe("cash_transfer.summary");
    expect(document.querySelector("#cash-transfer-rate")).toBeNull();
    one.unmount();

    const usd = { betweenCurrencies: true, destination: destinations[1] };
    mockUseCashTransfer.mockReturnValue(hookReturn({ ...usd, storedRate: "stored" }));
    const stored = renderModal();
    expect(text("#cash-transfer-summary")).toBe("cash_transfer.summary_converted");
    expect(text("#cash-transfer-rate-hint")).toBe("transfer.rate_stored");
    stored.unmount();

    mockUseCashTransfer.mockReturnValue(hookReturn({ ...usd, storedRate: "none", preview: null }));
    const none = renderModal();
    expect(text("#cash-transfer-rate-hint")).toBe("transfer.rate_none");
    expect(document.querySelector("#cash-transfer-summary")).toBeNull();
    none.unmount();

    mockUseCashTransfer.mockReturnValue(hookReturn({ ...usd, storedRate: "typed" }));
    renderModal();
    expect(document.querySelector("#cash-transfer-rate-hint")).toBeNull();
  });

  // TRF-072B — the core's refusal is said in the form.
  it("says what the core refuses", () => {
    mockUseCashTransfer.mockReturnValue(
      hookReturn({
        preview: null,
        isFormValid: false,
        error: { key: "cash.insufficient_cash_inline", vars: { balance: "4,250.00" } },
      }),
    );
    renderModal();
    expect(text("#cash-transfer-error")).toBe("cash.insufficient_cash_inline");
    expect(document.querySelector("#cash-transfer-submit")).toBeDisabled();
  });

  // The fields report what is typed, and the form saves through the hook.
  it("hands the fields and the save to the hook", () => {
    const hook = hookReturn({ betweenCurrencies: true, destination: destinations[1] });
    mockUseCashTransfer.mockReturnValue(hook);
    renderModal();
    const type = (id: string, value: string) =>
      fireEvent.change(document.querySelector(id) as Element, { target: { value } });
    type("#cash-transfer-to-account", "acc-usd");
    type("#cash-transfer-amount", "250");
    type("#cash-transfer-rate", "2");
    type("#cash-transfer-note", "kept");
    expect(hook.handleChange.mock.calls).toEqual([
      ["toAccountId", "acc-usd"],
      ["amount", "250"],
      ["rate", "2"],
      ["note", "kept"],
    ]);
    fireEvent.submit(document.querySelector("#cash-transfer-form") as Element);
    expect(hook.handleSubmit).toHaveBeenCalled();
  });

  // TRF-074 — a correction keeps its accounts: the receiving account is not chosen again.
  it("fixes the receiving account of a correction", () => {
    mockUseCashTransfer.mockReturnValue(hookReturn());
    renderModal({
      transferId: "trf-1",
      toAccountId: "acc-savings",
      initialDate: "2026-06-22",
      initialAmount: "1000.000",
      initialRate: "1.000",
      initialNote: "",
    });
    expect(document.querySelector("#cash-transfer-to-account")).toBeDisabled();
    expect(mockUseCashTransfer.mock.lastCall?.[0].editMode.transferId).toBe("trf-1");
  });
});
