import { act, fireEvent, render, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, Asset, Transaction } from "@/bindings";
import { BuyTransactionModal } from "@/features/account_details/buy_transaction/BuyTransactionModal";
import { AddTransactionModal } from "@/features/transactions/add_transaction/AddTransactionModal";
import { AddTransactionPage } from "@/features/transactions/add_transaction_page/AddTransactionPage";
import { EditTransactionModal } from "@/features/transactions/edit_transaction_modal/EditTransactionModal";
import i18n from "@/i18n/config";
import { useDepositRequest } from "@/lib/depositRequest";
import { useAppStore } from "@/lib/store";
import { DepositMount } from "./DepositMount";

const { buyHolding, correctTransaction, recordDeposit, validateTransactionDraft } = vi.hoisted(
  () => ({
    buyHolding: vi.fn(),
    correctTransaction: vi.fn(),
    recordDeposit: vi.fn(),
    validateTransactionDraft: vi.fn(),
  }),
);

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
  useSearch: () => ({ prefillAssetId: "asset-1", prefillAccountId: "account-1" }),
}));
vi.mock("@/features/transactions/gateway", () => ({
  transactionGateway: {
    buyHolding,
    correctTransaction,
    validateTransactionDraft,
    getNonCashAssets: async () => ({ status: "ok", data: useAppStore.getState().assets }),
    subscribeToEvents: async () => () => {},
  },
}));
vi.mock("@/features/account_details/gateway", () => ({
  accountDetailsGateway: {
    recordDeposit,
    validateTransactionDraft,
    getHoldingSnapshotAsOf: async () => ({
      status: "ok",
      data: { quantity: "0", average_price: 0 },
    }),
  },
}));
vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() } }));

const element = (id: string) => document.getElementById(id) as HTMLInputElement;
const lacking = (balance: number) => ({
  status: "error",
  error: { code: "InsufficientCash", current_balance_micros: balance * 1_000_000, currency: "EUR" },
});
const purchase = {
  id: "tx-1",
  account_id: "account-1",
  asset_id: "asset-1",
  transaction_type: "Purchase",
  date: "2026-03-04",
  quantity: "10",
  unit_price: 90_000_000,
  exchange_rate: 1_000_000,
  fees: 0,
  total_amount: 900_000_000,
  note: null,
} as Transaction;
const noop = () => {};

/** Each form that refuses a purchase for lack of cash: its fields' prefix, and its form. */
const forms = [
  [
    "a holding's row",
    "buy-trx",
    () => (
      <BuyTransactionModal
        isOpen
        onClose={noop}
        accountId="account-1"
        accountName="PEA"
        assetId="asset-1"
        assetName="Ardent"
        assetCurrency="EUR"
        onSubmitSuccess={noop}
      />
    ),
  ],
  [
    "the new transaction's dialog",
    "trx",
    () => (
      <AddTransactionModal
        isOpen
        onClose={noop}
        prefillAssetId="asset-1"
        prefillAccountId="account-1"
      />
    ),
  ],
  ["the new transaction's page", "trx", () => <AddTransactionPage />],
  [
    "a correction",
    "edit-trx",
    () => <EditTransactionModal isOpen onClose={noop} transaction={purchase} />,
  ],
] as const;

describe.each(forms)("a purchase refused for lack of cash, from %s", (_name, prefix, form) => {
  const submit = () =>
    fireEvent.submit(element(`${prefix}-quantity`).closest("form") as HTMLFormElement);

  beforeEach(async () => {
    vi.clearAllMocks();
    await i18n.changeLanguage("en");
    act(() => useDepositRequest.getState().close());
    validateTransactionDraft.mockResolvedValue({
      status: "ok",
      data: { unit_price: 120_000_000, total_amount: 1_200_000_000, estimated_pnl: null },
    });
    for (const recorded of [buyHolding, correctTransaction]) {
      recorded.mockResolvedValue(lacking(1_000));
    }
    recordDeposit.mockResolvedValue({ status: "ok", data: {} });
    useAppStore.setState({
      assets: [{ id: "asset-1", name: "Ardent", reference: "ARD", currency: "EUR" }] as Asset[],
      accounts: [{ id: "account-1", name: "PEA", currency: "EUR" }] as Account[],
    });
  });

  /** The purchase typed, sent and refused. */
  const refused = async () => {
    const user = userEvent.setup();
    render(
      <>
        {form()}
        <DepositMount />
      </>,
    );
    fireEvent.change(element(`${prefix}-date`), { target: { value: "3/5/2026" } });
    await user.clear(element(`${prefix}-quantity`));
    await user.type(element(`${prefix}-quantity`), "10");
    await user.clear(element(`${prefix}-unit-price`));
    await user.type(element(`${prefix}-unit-price`), "120");
    await user.type(element(`${prefix}-note`), "monthly");
    await waitFor(() => expect(document.querySelector("button[type='submit']")).toBeEnabled());
    submit();
    await waitFor(() => expect(element(`${prefix}-deposit`)).not.toBeNull());
  };

  const expectAsTyped = () => {
    expect(element("deposit-transaction-form")).toBeNull();
    expect(element(`${prefix}-error`)).toBeNull();
    expect(element(`${prefix}-date`)).toHaveValue("3/5/2026");
    expect(element(`${prefix}-quantity`)).toHaveValue("10");
    expect(element(`${prefix}-unit-price`)).toHaveValue("120");
    expect(element(`${prefix}-note`)).toHaveValue("monthly");
  };

  // #1679 (the validated mock) — the three languages.
  it.each([
    ["en", "Record a deposit"],
    ["fr", "Enregistrer un dépôt"],
    ["de", "Eine Einzahlung erfassen"],
  ])("names the way to the deposit in %s", async (language, words) => {
    await refused();
    await act(() => i18n.changeLanguage(language));
    expect(element(`${prefix}-deposit`)).toHaveTextContent(words);
  });

  // CSH-S4, CSH-S6, CSH-S7 — the deposit of the purchase's account, at its date; once recorded,
  // the purchase is there as typed, recorded only when sent again. Refused again for a deposit
  // that is not enough, it offers the deposit again.
  it("records the deposit, then finds the purchase as typed", async () => {
    await refused();
    const sent = buyHolding.mock.calls.length + correctTransaction.mock.calls.length;
    fireEvent.click(element(`${prefix}-deposit`));
    expect(element("deposit-trx-account")).toHaveValue("PEA");
    expect(element("deposit-trx-date")).toHaveValue("3/5/2026");
    fireEvent.change(element("deposit-trx-amount"), { target: { value: "100" } });
    fireEvent.submit(element("deposit-transaction-form"));

    await waitFor(expectAsTyped);
    expect(recordDeposit).toHaveBeenCalledWith({
      account_id: "account-1",
      date: "2026-03-05",
      amount_micros: 100_000_000,
      note: null,
    });
    expect(buyHolding.mock.calls.length + correctTransaction.mock.calls.length).toBe(sent);

    buyHolding.mockResolvedValue(lacking(1_100));
    correctTransaction.mockResolvedValue(lacking(1_100));
    submit();
    await waitFor(() => expect(element(`${prefix}-error`)).toHaveTextContent("1,100.00 EUR"));
    expect(element(`${prefix}-deposit`)).not.toBeNull();
  });

  // CSH-S4, CSH-S6 — sent again once the cash is there, the purchase is recorded as typed.
  it("records the purchase as typed once sent again", async () => {
    await refused();
    fireEvent.click(element(`${prefix}-deposit`));
    fireEvent.change(element("deposit-trx-amount"), { target: { value: "200" } });
    fireEvent.submit(element("deposit-transaction-form"));
    await waitFor(expectAsTyped);

    const record = prefix === "edit-trx" ? correctTransaction : buyHolding;
    const sent = record.mock.calls.length;
    record.mockResolvedValue({ status: "ok", data: purchase });
    submit();
    await waitFor(() => expect(record).toHaveBeenCalledTimes(sent + 1));
    expect(record.mock.lastCall?.at(-1)).toMatchObject({
      date: "2026-03-05",
      quantity: "10",
      unit_price: 120_000_000,
      note: "monthly",
    });
    expect(element(`${prefix}-error`)).toBeNull();
  });

  // CSH-S5 — the deposit given up: nothing recorded, the purchase as typed.
  it("gives the deposit up, then finds the purchase as typed", async () => {
    await refused();
    fireEvent.click(element(`${prefix}-deposit`));
    fireEvent.click(element("deposit-trx-cancel"));
    await waitFor(expectAsTyped);
    expect(recordDeposit).not.toHaveBeenCalled();
  });

  // CSH-081 — a refusal for another reason leads to no deposit.
  it("offers no deposit for another refusal", async () => {
    await refused();
    buyHolding.mockResolvedValue({ status: "error", error: { code: "DateTooOld" } });
    correctTransaction.mockResolvedValue({ status: "error", error: { code: "DateTooOld" } });
    submit();
    await waitFor(() => expect(element(`${prefix}-deposit`)).toBeNull());
    expect(element(`${prefix}-error`)).not.toBeNull();
  });
});
