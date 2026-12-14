/**
 * E2E tests — Problem report (REP)
 *
 * Spec:     docs/spec/problem-report.md
 * Contract: docs/contracts/problem-report-contract.md
 *
 * Spec rules covered by this file:
 *   REP-S1  — after a refused withdrawal, the report says what was done and why it was refused,
 *             with the account, the amounts and the currency masked
 *   REP-022 — the values show once unmasked, and the next report is masked again
 *
 * Seed strategy: one account and one deposit via IPC; the withdrawal goes through its form, so
 * the refusal is logged as a user's is.
 *
 * Not covered here: sending, which opens the user's browser or email program
 * (`orchestrator_tests.rs` holds the link each is given).
 */

import assert from "node:assert";
import { $, browser } from "@wdio/globals";
import { isoToDisplayDate } from "../helpers/date";
import { dismissLeftoverModal } from "../helpers/modal";
import { navigateToAccountDetails, navigateToAccounts } from "../helpers/navigation";
import { setReactInputValue } from "../helpers/react";
import { captureScreen } from "../helpers/screenshot";
import { seedAccount, seedDeposit } from "../helpers/seed";

const ACCOUNT_NAME = "Zephyr E2E REP";
const DEPOSIT = 12_450_000_000;
const WITHDRAWN_ON = isoToDisplayDate("2020-03-03");

async function openReport(): Promise<string> {
  await $("#nav-problem-report").click();
  const log = await $("#problem-report-log");
  await log.waitForExist({ timeout: 15000 });
  return log.getText();
}

describe("problem_report", () => {
  let accountId: string;

  before(async () => {
    accountId = await seedAccount(ACCOUNT_NAME);
    await seedDeposit(accountId, "2020-03-02", DEPOSIT);
  });

  beforeEach(async () => {
    await dismissLeftoverModal();
  });

  it("tells a refusal without a name or an amount, until the values are shown", async () => {
    await navigateToAccounts();
    await navigateToAccountDetails(accountId);
    const withdraw = await $("#action-record-withdrawal-system-cash-eur");
    await withdraw.waitForClickable({ timeout: 15000 });
    await withdraw.click();
    await $("#withdrawal-transaction-form").waitForExist({ timeout: 15000 });
    await setReactInputValue("withdrawal-trx-date", WITHDRAWN_ON);
    await setReactInputValue("withdrawal-trx-amount", "99999");
    await $('button[type="submit"][form="withdrawal-transaction-form"]').click();
    await $("#withdrawal-transaction-modal [role='alert']").waitForExist({ timeout: 15000 });
    await $("#withdrawal-transaction-modal-close").click();
    await $("#withdrawal-transaction-modal").waitForExist({ timeout: 15000, reverse: true });

    const masked = await openReport();
    assert.match(masked, /creating account .*name=Zx{9}/);
    assert.match(masked, /record_deposit .*amount=x{10}/);
    assert.match(masked, /InsufficientCash/);
    // After its label, every value is a letter and nine x, or ten x.
    assert.doesNotMatch(masked, /=(?!(?:\p{L}x{9}|x{10})(?!\p{L}))/u);
    // Nor does one stand anywhere else, whole as the log writes it.
    assert.doesNotMatch(masked, /Zephyr|12450000000|99999|\bEUR\b/);

    await captureScreen("problem-report");

    await $("#problem-report-mask").click();
    await browser.waitUntil(
      async () => (await $("#problem-report-log").getText()).includes(ACCOUNT_NAME),
      { timeout: 15000, timeoutMsg: "the values are not shown" },
    );
    assert.ok((await $("#problem-report-log").getText()).includes(`amount=${DEPOSIT}`));

    await $("#problem-report-dialog-close").click();
    await $("#problem-report-dialog").waitForExist({ timeout: 15000, reverse: true });
    const next = await openReport();
    assert.match(next, /name=Zx{9}/);
    assert.doesNotMatch(next, /Zephyr/);
  });
});
