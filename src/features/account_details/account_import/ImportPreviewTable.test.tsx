import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { OperationRead, PreviewRow } from "@/bindings";
import { ImportPreviewTable } from "./ImportPreviewTable";
import { rowViewOf } from "./previewPresenter";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, unknown>) =>
      vars ? `${key} ${JSON.stringify(vars)}` : key,
    i18n: { language: "en" },
  }),
}));

const M = 1_000_000;
const buy: OperationRead = {
  date: "2025-02-14",
  asset: { isin: null, reference: null, name: "Demo" },
  currency: null,
  figures: { type: "Purchase", quantity: 30 * M, unit_price: 50 * M, fees: 0 },
};
const rows: PreviewRow[] = [
  {
    line: 7,
    amount: 1500 * M,
    status: { status: "Ready", asset_id: "a", funding: 1300 * M, operation: buy },
  },
  {
    line: 3,
    amount: 1500 * M,
    status: {
      status: "Rejected",
      reason: {
        code: "ManualEntry",
        refusal: { code: "Oversell", available: "1", requested: "2" },
      },
      operation: buy,
    },
  },
  {
    line: 9,
    amount: null,
    status: {
      status: "NotImported",
      label: "DIVISION",
      date: "2025-03-20",
      asset: { isin: null, reference: null, name: "Demo" },
    },
  },
];

// IMP-066 — the rows in the file's order, each with its figures and what it has to say.
describe("ImportPreviewTable", () => {
  const table = () =>
    render(<ImportPreviewTable rows={rows.map(rowViewOf)} currency="EUR" />).container;

  it("lists the rows in the order given, with date, quantity and amount", () => {
    const shown = [...table().querySelectorAll("tbody[id^='account-import-row-']")];
    expect(shown.map((row) => row.id)).toEqual([
      "account-import-row-7",
      "account-import-row-3",
      "account-import-row-9",
    ]);
    const first = shown[0]?.textContent ?? "";
    expect(first).toContain("Demo");
    // NUM-014 — no useless zero.
    expect(shown[0]?.querySelectorAll("td")[5]?.textContent).toBe("30");
    expect(first).toContain("1,500.00");
  });

  it("says under a row the deposit it needs, its refusal, or that the mapper leaves it out", () => {
    table();
    const note = (line: number) =>
      document.getElementById(`account-import-note-${line}`)?.textContent;
    expect(note(7)).toContain("account_import.note_funding");
    expect(note(7)).toContain("1,300.00");
    expect(note(3)).toBeTruthy();
    expect(note(9)).toBe("account_import.note_not_imported");
  });

  // IMP-030, IMP-037 — an amount is shown in the currency it is known to be in.
  describe("the currency of an amount", () => {
    const shows = (amount: string, currency: string | null, status: "Ready" | "OtherCurrency") => {
      const operation = { ...buy, currency };
      const row: PreviewRow = {
        line: 4,
        amount: 360_000,
        status:
          status === "Ready"
            ? { status, asset_id: "a", funding: null, operation }
            : { status: "Rejected", reason: { code: status }, operation },
      };
      const { unmount } = render(<ImportPreviewTable rows={[rowViewOf(row)]} currency="EUR" />);
      expect(screen.getByText(amount)).toBeInTheDocument();
      unmount();
    };

    it("is the row's own when the file names it", () => {
      shows("$0.36", "USD", "OtherCurrency");
      shows("€0.36", "eur", "Ready");
    });

    it("is the account's when the file names none", () => {
      shows("€0.36", null, "Ready");
    });

    it("is not said when the asset is in another currency and the file names none", () => {
      shows("0.36", null, "OtherCurrency");
    });
  });

  // IMP-036B — the transfer a row already is gives its date when it is not the row's.
  it("gives the date of the transfer a row already is, when it is another", () => {
    const deposit = (line: number, transfer_date: string | null): PreviewRow => ({
      line,
      amount: 300 * M,
      status: {
        status: "AlreadyRecorded",
        asset_id: null,
        transfer_date,
        operation: {
          date: "2026-04-08",
          asset: { isin: null, reference: null, name: null },
          currency: null,
          figures: { type: "Deposit", amount: 300 * M },
        },
      },
    });
    const shown = [deposit(2, "2026-04-07"), deposit(3, null)].map(rowViewOf);
    const { container } = render(<ImportPreviewTable rows={shown} currency="EUR" />);
    expect(container.querySelector("#account-import-note-2")?.textContent).toBe(
      'account_import.note_transfer {"date":"4/7/2026"}',
    );
    expect(container.querySelector("#account-import-note-3")).toBeNull();
  });
});
