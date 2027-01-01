import { render } from "@testing-library/react";
import i18next from "i18next";
import { I18nextProvider, initReactI18next } from "react-i18next";
import { expect, it } from "vitest";
import type { OperationRead, PreviewRow } from "@/bindings";
import de from "@/i18n/locales/de/common.json";
import en from "@/i18n/locales/en/common.json";
import fr from "@/i18n/locales/fr/common.json";
import { ImportPreviewTable } from "./ImportPreviewTable";
import { rowViewOf } from "./previewPresenter";

const M = 1_000_000;
const resources = { en, fr, de };

/** A row that takes `amount` out of an account that holds 500.00 on 9 March. */
const refused = (type: "Withdrawal" | "AccountFee"): PreviewRow => {
  const operation: OperationRead = {
    date: "2026-03-09",
    asset: { isin: null, reference: null, name: null },
    currency: null,
    figures: { type, amount: 800 * M },
  };
  const refusal = {
    code: "InsufficientCash",
    current_balance_micros: 500 * M,
    currency: "EUR",
  } as const;
  const reason = { code: "ManualEntry", refusal } as const;
  return { line: 3, amount: 800 * M, status: { status: "Rejected", reason, operation } };
};

// IMP-035, CSH-081 (the validated mock) — the cash there is, on the row's date or later.
it.each([
  ["en", "The cash doesn't fund it: €500.00 on 3/9/2026 or later."],
  ["fr", "Le solde ne le couvre pas : 500,00 € au 09/03/2026 ou après."],
  ["de", "Die Liquidität reicht nicht: 500,00 € am 9.3.2026 oder danach."],
] as const)("#1622 says in %s the cash a refused row had", async (lng, sentence) => {
  const i18n = i18next.createInstance();
  await i18n.use(initReactI18next).init({
    lng,
    resources: { [lng]: { translation: resources[lng] } },
    interpolation: { escapeValue: false },
  });
  const rows = [refused("Withdrawal"), { ...refused("AccountFee"), line: 4 }].map(rowViewOf);
  render(
    <I18nextProvider i18n={i18n}>
      <ImportPreviewTable rows={rows} currency="EUR" />
    </I18nextProvider>,
  );
  for (const line of [3, 4]) {
    const note = document.getElementById(`account-import-note-${line}`)?.textContent;
    expect(note?.replace(/[\u00a0\u202f]/g, " ")).toBe(sentence);
  }
});
