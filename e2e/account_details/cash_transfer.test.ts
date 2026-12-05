/**
 * E2E tests — a cash transfer between two accounts, from the Cash row
 * (docs/surfaces/window.md § cash-transfer-form).
 *
 * Spec rules covered:
 *   TRF-072 / TRF-072B — between two currencies, the form shows what the receiving account
 *     gets at the stored rate, as the core previews it; recorded, the cash leaves one account
 *     and reaches the other
 *   TRF-073 / TRF-072B — more than the cash held is refused in the form, before any save
 *   TRF-074 — a cash transfer is corrected as one from its side in the cash journal
 *
 * Seed strategy: each scenario seeds its own two accounts, the sending one holding cash (the
 * action shows only then), through IPC.
 */

import assert from "node:assert";
import { $ } from "@wdio/globals";
import { isoToDisplayDate } from "../helpers/date";
import { waitForFigure } from "../helpers/figure";
import { dismissLeftoverModal } from "../helpers/modal";
import { navigateToAccountDetails, navigateToAccounts } from "../helpers/navigation";
import { setReactInputValue } from "../helpers/react";
import { captureScreen } from "../helpers/screenshot";
import { seedAccount, seedCashTransfer, seedCurrencyRate, seedDeposit } from "../helpers/seed";

const CASH_TRANSFER_ACTION = "#action-transfer-cash-system-cash-eur";
const SUBMIT = 'button[type="submit"][form="cash-transfer-form"]';

const DATES = {
  converted: isoToDisplayDate("2019-07-12"),
  refused: isoToDisplayDate("2019-08-14"),
} as const;

const cashBalance = (currency: string) => `#holding-cash-balance-system-cash-${currency}`;

/** Opens the cash transfer form of the account shown and waits for it. */
async function openCashTransferForm() {
  const action = await $(CASH_TRANSFER_ACTION);
  await action.waitForClickable({ timeout: 8000 });
  await action.click();
  const form = await $("form#cash-transfer-form");
  await form.waitForExist({ timeout: 8000 });
  return form;
}

describe("cash transfer", () => {
  beforeEach(async () => {
    await dismissLeftoverModal();
  });

  it("TRF-072: a cash transfer between currencies moves the cash at the stored rate", async () => {
    const fromId = await seedAccount("E2E Cash Transfer From TRF-072");
    const toId = await seedAccount("E2E Cash Transfer To TRF-072", "USD");
    await seedDeposit(fromId, "2019-07-01", 1_000_000_000); // 1 000 EUR
    await seedCurrencyRate("EUR", "USD", "2019-07-10", 1.085);

    await navigateToAccounts();
    await navigateToAccountDetails(fromId);
    const form = await openCashTransferForm();

    await setReactInputValue("cash-transfer-date", DATES.converted);
    await (await $("#cash-transfer-to-account")).selectByAttribute("value", toId);
    await setReactInputValue("cash-transfer-amount", "300");

    // The core's preview: 300 EUR at 1.085 is 325.50 USD (TRF-072B).
    await waitForFigure("#cash-transfer-summary", "325.50", "What the receiving account gets");
    await captureScreen("cash-transfer-form");

    const submitBtn = await $(SUBMIT);
    await submitBtn.waitForEnabled({ timeout: 5000 });
    await submitBtn.click();
    await form.waitForExist({ timeout: 8000, reverse: true });

    // 1 000 − 300 left in the sending account; 325.50 USD in the receiving one.
    await waitForFigure(cashBalance("eur"), "700.00", "The sending account's cash");
    await navigateToAccounts();
    await navigateToAccountDetails(toId);
    await waitForFigure(cashBalance("usd"), "325.50", "The receiving account's cash");
  });

  it("TRF-073: more than the cash held is refused in the form", async () => {
    const fromId = await seedAccount("E2E Cash Transfer From TRF-073");
    const toId = await seedAccount("E2E Cash Transfer To TRF-073");
    await seedDeposit(fromId, "2019-08-01", 100_000_000); // 100 EUR

    await navigateToAccounts();
    await navigateToAccountDetails(fromId);
    const form = await openCashTransferForm();

    await setReactInputValue("cash-transfer-date", DATES.refused);
    await (await $("#cash-transfer-to-account")).selectByAttribute("value", toId);
    await setReactInputValue("cash-transfer-amount", "999");

    // The refusal names the cash held: the insufficient-cash one, not any error (TRF-073).
    await waitForFigure('form#cash-transfer-form [role="alert"]', "100.00", "The refusal");
    const submitBtn = await $(SUBMIT);
    await submitBtn.waitForEnabled({ timeout: 5000, reverse: true });
    assert.strictEqual(await submitBtn.isEnabled(), false, "Nothing refused is saved (TRF-072B)");
    assert.ok(await form.isExisting(), "The form stays open");
  });

  it("TRF-074: a cash transfer is corrected as one from the cash journal", async () => {
    const fromId = await seedAccount("E2E Cash Transfer From TRF-074");
    const toId = await seedAccount("E2E Cash Transfer To TRF-074");
    await seedDeposit(fromId, "2019-09-01", 1_000_000_000); // 1 000 EUR
    const outId = await seedCashTransfer(fromId, toId, "2019-09-10", 300_000_000);

    await navigateToAccounts();
    await navigateToAccountDetails(fromId);
    const journal = await $("#action-view-transactions-system-cash-eur");
    await journal.waitForClickable({ timeout: 8000 });
    await journal.click();

    // Its side in the journal opens the cash transfer form on the whole transfer.
    const edit = await $(`#txl-edit-${outId}`);
    await edit.waitForClickable({ timeout: 8000 });
    await edit.click();
    const form = await $("form#cash-transfer-form");
    await form.waitForExist({ timeout: 8000 });

    await setReactInputValue("cash-transfer-amount", "400");
    await waitForFigure("#cash-transfer-summary", "400.00", "The corrected amount");
    const submitBtn = await $(SUBMIT);
    await submitBtn.waitForEnabled({ timeout: 5000 });
    await submitBtn.click();
    await form.waitForExist({ timeout: 8000, reverse: true });

    // The side keeps its identity and shows the corrected amount.
    await waitForFigure(`#txl-row-${outId}`, "400.00", "The corrected side");
  });
});
