/**
 * E2E — the demo (#506), through the real window and the real commands: opened from
 * Settings › Your data on the suite's French portfolio, read-only under its banner, then
 * left for the user's own accounts.
 *
 * Spec rules covered: DEM-011, DEM-012 (DEM-012-E1), DEM-013 (DEM-013-E1), DEM-016, DEM-020, DEM-023A.
 */
import assert from "node:assert";
import { $, browser } from "@wdio/globals";
import { dismissLeftoverModal } from "../helpers/modal";
import {
  closeSettings,
  navigateToAccounts,
  navigateToGeneral,
  navigateToYourData,
} from "../helpers/navigation";
import { waitForSelectValue } from "../helpers/react";
import { captureScreen } from "../helpers/screenshot";
import { invokeCommand, seedAccount } from "../helpers/seed";

/** The first row of the accounts' table, whichever account it shows. */
const FIRST_ROW = 'tr[id^="account-row-"]:nth-child(1 of [id^="account-row-"])';

/** Leaves the demo when it is open. */
async function leaveTheDemo(): Promise<void> {
  const banner = await $("#demo-banner");
  if (!(await banner.isExisting())) return;
  await dismissLeftoverModal();
  await (await $("#demo-leave")).click();
  await banner.waitForExist({ timeout: 10000, reverse: true });
}

describe("the demo", () => {
  let ownRow: string;

  before(async () => {
    ownRow = `#account-row-${await seedAccount("E2E 506 Own Account")}`;
  });

  beforeEach(async () => {
    await dismissLeftoverModal();
  });

  // A failure leaves the window out of the demo, where nothing can be added.
  after(leaveTheDemo);

  it("opens read-only on its accounts and is left for the user's own", async () => {
    await navigateToAccounts();
    await (await $(ownRow)).waitForExist({ timeout: 10000 });
    await navigateToYourData();
    const explore = await $("#settings-open-demo");
    await explore.waitForEnabled({ timeout: 10000 });
    await explore.click();

    // DEM-011-E1, DEM-016 — the French demo's accounts, under its banner; Settings closed.
    const banner = await $("#demo-banner");
    await banner.waitForExist({ timeout: 20000 });
    await (await $("#settings-close")).waitForExist({ timeout: 10000, reverse: true });
    await (await $(ownRow)).waitForExist({ timeout: 10000, reverse: true });
    await (await $(FIRST_ROW)).waitForExist({ timeout: 10000 });
    // DEM-020, DEM-023A — nothing to add; no profile to choose in the header.
    assert.strictEqual(await (await $("#fab-add-account")).isExisting(), false);
    assert.strictEqual(await (await $("#profile-chip")).isExisting(), false);
    await captureScreen("demo");

    // DEM-013 — leaving returns to the user's accounts, with their actions.
    await (await $("#demo-leave")).click();
    await banner.waitForExist({ timeout: 10000, reverse: true });
    await (await $("#fab-add-account")).waitForExist({ timeout: 10000 });
    await (await $("#profile-chip")).waitForExist({ timeout: 10000 });
    await (await $(ownRow)).waitForExist({ timeout: 10000 });
  });

  // DEM-012-E1, DEM-013-E1, DEM-S2 — a British portfolio still in euros, another profile in
  // use: once the British demo, in pounds, is left, the profile's account shows, and the
  // country and the reference currency are as they were.
  it("returns to the profile in use, its settings unchanged", async () => {
    const profiles = await invokeCommand<{ in_use: string }>("list_profiles");
    const children = await invokeCommand<{ id: string }>("create_profile", {
      name: "E2E Children",
    });
    try {
      await invokeCommand("set_profile_in_use", { profileId: children.id });
      await invokeCommand("set_portfolio_country", { country: "GB" });
      const childRow = `#account-row-${await seedAccount("E2E 1033 Child Account")}`;
      await navigateToAccounts();
      await (await $(childRow)).waitForExist({ timeout: 10000 });

      await navigateToYourData();
      const explore = await $("#settings-open-demo");
      await explore.waitForEnabled({ timeout: 10000 });
      await explore.click();
      await (await $("#demo-banner")).waitForExist({ timeout: 20000 });
      await leaveTheDemo();

      await (await $(childRow)).waitForExist({ timeout: 10000 });
      assert.strictEqual(await (await $(ownRow)).isExisting(), false);
      await waitForSelectValue(await navigateToGeneral(), "GB");
      const currency = await $("#settings-reference-currency");
      await currency.waitForExist({ timeout: 10000 });
      await waitForSelectValue(currency, "EUR");
      await closeSettings();
    } finally {
      await leaveTheDemo();
      await invokeCommand("set_portfolio_country", { country: "FR" });
      await invokeCommand("set_profile_in_use", { profileId: profiles.in_use });
    }
    await browser.waitUntil(async () => (await $(ownRow)).isExisting(), { timeout: 10000 });
  });
});
