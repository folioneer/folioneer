import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { FractionModal } from "./FractionModal";

const { mockUseFractionTransaction } = vi.hoisted(() => ({
  mockUseFractionTransaction: vi.fn(),
}));

vi.mock("./useFractionTransaction", () => ({
  useFractionTransaction: (...args: unknown[]) => mockUseFractionTransaction(...args),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, unknown>) =>
      vars && "date" in vars ? `${key} ${String(vars.date)}` : key,
    i18n: { language: "en" },
  }),
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

const makeHookReturn = (overrides: Record<string, unknown> = {}) => ({
  formData: { quantity: "", cash: "", paidOn: "2026-06-18", operationId: "", note: "" },
  operations: [
    { id: "op-1", transaction_type: "Split", date: "2026-06-12", split_factor: 1_500_000 },
    { id: "op-2", transaction_type: "FreeShares", date: "2026-05-02", quantity: "3" },
  ],
  preview: null,
  error: null,
  isSubmitting: false,
  isFormValid: false,
  handleChange: vi.fn(),
  handleSubmit: vi.fn((e: React.FormEvent) => e.preventDefault()),
  ...overrides,
});

const PROPS = {
  isOpen: true,
  onClose: vi.fn(),
  accountId: "account-1",
  target: { assetId: "asset-1", assetName: "Acme Corp" },
  accountCurrency: "EUR",
  onSubmitSuccess: vi.fn(),
};

describe("FractionModal (FRA-010 / FRA-013A)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // FRA-013A — none by default, then the operations the core listed, in its order.
  it("offers no operation first, then each operation the core listed", () => {
    mockUseFractionTransaction.mockReturnValue(makeHookReturn());
    render(<FractionModal {...PROPS} />);

    const options = Array.from(
      document.querySelectorAll<HTMLOptionElement>("#fraction-trx-operation option"),
    ).map((option) => [option.value, option.textContent]);
    expect(options).toEqual([
      ["", "fraction.operation_none"],
      ["op-1", "fraction.operation_split 6/12/2026"],
      ["op-2", "fraction.operation_free_shares 5/2/2026"],
    ]);
    expect(document.querySelector("#fraction-trx-summary")).toBeNull();
    expect(screen.getByRole("button", { name: "fraction.action_record" })).toBeDisabled();
  });

  it("hands the operation chosen and the figures typed to the hook", () => {
    const handleChange = vi.fn();
    mockUseFractionTransaction.mockReturnValue(makeHookReturn({ handleChange }));
    render(<FractionModal {...PROPS} />);

    fireEvent.change(document.querySelector("#fraction-trx-operation") as HTMLSelectElement, {
      target: { value: "op-1" },
    });
    fireEvent.change(document.querySelector("#fraction-trx-note") as HTMLTextAreaElement, {
      target: { value: "Paid late" },
    });

    expect(handleChange).toHaveBeenCalledWith("operationId", "op-1");
    expect(handleChange).toHaveBeenCalledWith("note", "Paid late");
  });

  // FRA-025A — the core's summary, the refusal stated, and the save.
  it("shows the core's summary and saves through the hook", () => {
    const handleSubmit = vi.fn((e: React.FormEvent) => e.preventDefault());
    mockUseFractionTransaction.mockReturnValue(
      makeHookReturn({
        isFormValid: true,
        handleSubmit,
        preview: {
          quantity: "0.5",
          date: "2026-06-18",
          cash: 12_400_000,
          cost: 10_250_000,
          realized_pnl: 2_150_000,
          held_after: "39",
          brought_in: null,
        },
      }),
    );
    render(<FractionModal {...PROPS} />);

    const summary = document.querySelector("#fraction-trx-summary");
    expect(summary?.children).toHaveLength(2);
    expect(summary).toHaveTextContent("fraction.summary_held");
    expect(screen.getByRole("button", { name: "fraction.action_record" })).toBeEnabled();
    fireEvent.submit(document.querySelector("#fraction-trx-form") as HTMLFormElement);
    expect(handleSubmit).toHaveBeenCalledTimes(1);
  });

  it("states the refusal the hook holds", () => {
    mockUseFractionTransaction.mockReturnValue(
      makeHookReturn({ error: { key: "error.FractionOperationNotFound" } }),
    );
    render(<FractionModal {...PROPS} />);

    expect(screen.getByRole("alert")).toHaveTextContent("error.FractionOperationNotFound");
  });
});
