/**
 * E2E tests — a fraction sold for cash, recorded on its own from its holding (FRA)
 *
 * Spec:     docs/spec/fraction.md
 * Contract: docs/contracts/account-contract.md § record_fraction, preview_fraction,
 *           get_fraction_operations
 *
 * Spec rules covered by this file:
 *   Design: #993's mock — the row's action opens the form
 *   FRA-010  — the fraction, the cash paid for it and the day it was paid
 *   FRA-013A — the form offers the holding's split; the Fraction names it
 *   FRA-025A — the core's summary of the Fraction as typed
 *   FRA-020  — recording takes the fraction out of the holding
 *
 * Seed strategy:
 *   - category + asset + account + buy 10 units, then a 2-for-1 split, via IPC; the
 *     split's id is the option the scenario picks (a native <select>).
 *   - The figures are text inputs (CalcField) and the date a DateField, driven with
 *     setReactInputValue (E2E rules E6, E7).
 *
 * Why one scenario: each refusal (FRA-011, FRA-013A) is covered by the backend
 * integration tests and the form's Vitest tests.
 */

import { $, browser } from "@wdio/globals";
import { isoToDisplayDate } from "../helpers/date";
import { dismissLeftoverModal } from "../helpers/modal";
import { navigateToAccountDetails, navigateToAccounts } from "../helpers/navigation";
import { setReactInputValue } from "../helpers/react";
import { captureScreen } from "../helpers/screenshot";
import { seedAccount, seedAsset, seedBuy, seedCategory, seedSplit } from "../helpers/seed";

// Fixed past dates — one per write operation (E2E rule E9)
const DATES = {
  split: "2020-09-10",
  fraction: isoToDisplayDate("2020-09-18"),
} as const;

describe("fraction", () => {
  const ACCOUNT_NAME = "E2E Fraction FRA-013A";
  const ASSET_NAME = "E2E Asset FRA013A";
  let astId: string;
  let accId: string;
  let splitId: string;

  // 10 units bought, then split 2-for-1: 20 held, and one operation a Fraction may name.
  before(async () => {
    const catId = await seedCategory("E2E Cat FRA013A");
    accId = await seedAccount(ACCOUNT_NAME);
    astId = await seedAsset(ASSET_NAME, catId);
    await seedBuy(accId, astId, "2020-09-01", 10_000_000);
    splitId = await seedSplit(accId, astId, DATES.split, 2_000_000);
  });

  beforeEach(async () => {
    await dismissLeftoverModal();
  });

  it("FRA-010/013A/025A: record a fraction that names its split, the holding loses it", async () => {
    await navigateToAccounts();
    await navigateToAccountDetails(accId);

    // Step 1 — open the form from the holding row's action (#993's mock).
    const fractionBtn = await $(`#action-fraction-${astId}`);
    await fractionBtn.waitForExist({ timeout: 8000 });
    await fractionBtn.click();

    const form = await $("form#fraction-trx-form");
    await form.waitForExist({ timeout: 8000 });

    // Step 2 — the split is offered (FRA-013A); pick it by its id (locale-invariant).
    const operationSelect = await $("#fraction-trx-operation");
    await operationSelect.waitForExist({ timeout: 5000 });
    const splitOption = await $(`#fraction-trx-operation option[value="${splitId}"]`);
    await splitOption.waitForExist({ timeout: 8000 });
    await operationSelect.selectByAttribute("value", splitId);

    // Step 3 — the figures (FRA-010): half a share, 30 paid, on its own day.
    await setReactInputValue("fraction-trx-fraction-quantity", "0.5");
    await setReactInputValue("fraction-trx-fraction-cash", "30");
    await setReactInputValue("fraction-trx-fraction-paid-on", DATES.fraction);

    // Step 4 — the core's summary shows once the Fraction is previewed (FRA-025A).
    const summary = await $("#fraction-trx-summary");
    await summary.waitForExist({ timeout: 8000 });
    await captureScreen("account-details-fraction");

    // Step 5 — save; the form closes.
    const submitBtn = await $('button[type="submit"][form="fraction-trx-form"]');
    await submitBtn.waitForEnabled({ timeout: 5000 });
    await submitBtn.click();
    await form.waitForExist({ timeout: 8000, reverse: true });

    // Step 6 — the holding holds 20 − 0.5 (FRA-020); the decimal mark is the locale's.
    const holdingQty = await $(`#holding-quantity-${astId}`);
    await holdingQty.waitForExist({ timeout: 8000 });
    await browser.waitUntil(async () => /^19[.,]5$/.test(await holdingQty.getText()), {
      timeout: 8000,
      timeoutMsg: "Holding quantity must fall to 19.5 after the fraction is sold (FRA-020)",
    });
  });
});
