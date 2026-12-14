/**
 * E2E — the demo (#506), through the real window and the real commands: opened from
 * Settings › Your data on the suite's French portfolio, read-only under its banner, then
 * left for the user's own accounts.
 *
 * Spec rules covered: DEM-011, DEM-012, DEM-013, DEM-016, DEM-020, DEM-023A.
 */
import assert from "node:assert";
import { $ } from "@wdio/globals";
import { dismissLeftoverModal } from "../helpers/modal";
import { navigateToAccounts, navigateToYourData } from "../helpers/navigation";
import { captureScreen } from "../helpers/screenshot";
import { seedAccount } from "../helpers/seed";

/** The first row of the accounts' table, whichever account it shows. */
const FIRST_ROW = 'tr[id^="account-row-"]:nth-child(1 of [id^="account-row-"])';

describe("the demo", () => {
  let ownRow: string;

  before(async () => {
    ownRow = `#account-row-${await seedAccount("E2E 506 Own Account")}`;
  });

  beforeEach(async () => {
    await dismissLeftoverModal();
  });

  // A failure leaves the window out of the demo, where nothing can be added.
  after(async () => {
    const banner = await $("#demo-banner");
    if (!(await banner.isExisting())) return;
    await dismissLeftoverModal();
    await (await $("#demo-leave")).click();
    await banner.waitForExist({ timeout: 10000, reverse: true });
  });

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
});
