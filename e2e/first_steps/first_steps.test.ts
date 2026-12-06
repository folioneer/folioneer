/**
 * E2E — the first steps (#1030), through the real window and the real commands: the drawer's
 * entry and its count, the page, a step opening its screen, "Hide from the menu", and Settings ›
 * General bringing it back. The suite's portfolio is shared, so a step is either done or offers
 * its screen: each state is pinned by the unit tests of the use case and the page.
 *
 * Spec rules covered: FST-010, FST-011, FST-013, FST-014-E1.
 */
import assert from "node:assert";
import { $, $$, browser } from "@wdio/globals";
import { dismissLeftoverModal } from "../helpers/modal";
import { closeSettings, navigateToFirstSteps } from "../helpers/navigation";
import { captureScreen } from "../helpers/screenshot";

const STEPS = ["first-steps-account", "first-steps-holdings", "first-steps-prices"];

describe("the first steps", () => {
  beforeEach(async () => {
    await dismissLeftoverModal();
  });

  // FST-010, FST-014-E1 — three steps, no backup step; the drawer counts the steps done.
  it("lists three steps, counted in the drawer", async () => {
    await navigateToFirstSteps();
    for (const id of STEPS) {
      await (await $(`#${id}`)).waitForExist({ timeout: 10000 });
    }
    assert.strictEqual(await (await $("#first-steps-backup")).isExisting(), false);
    const done = (await $$('#first-steps li[data-done="true"]')).length;
    const count = await $("#nav-first-steps-count");
    await count.waitForExist({ timeout: 10000 });
    assert.strictEqual(await count.getText(), `${done}/3`);
    await captureScreen("first-steps");
  });

  // FST-011 — "Create an account" opens the account form, or the step says "Done".
  it("opens the account form from its step, or shows it done", async () => {
    await navigateToFirstSteps();
    const create = await $("#first-steps-action-create-account");
    if (await create.isExisting()) {
      await create.click();
      await (await $("#add-account-dialog")).waitForExist({ timeout: 10000 });
      await dismissLeftoverModal();
    } else {
      await (await $("#first-steps-account-done")).waitForExist({ timeout: 10000 });
    }
  });

  // FST-013 — "Choose a price source" opens Settings on Prices, or the step says "Done".
  it("opens the price source from its step, or shows it done", async () => {
    await navigateToFirstSteps();
    const choose = await $("#first-steps-action-price-source");
    if (await choose.isExisting()) {
      await choose.click();
      const prices = await $("#settings-section-prices");
      await prices.waitForExist({ timeout: 10000 });
      await browser.waitUntil(async () => (await prices.getAttribute("aria-current")) === "true", {
        timeout: 10000,
        timeoutMsg: "Settings must open on Prices",
      });
      await closeSettings();
    } else {
      await (await $("#first-steps-prices-done")).waitForExist({ timeout: 10000 });
    }
  });

  // #1030 — "Hide from the menu" takes the entry out; Settings › General brings it back.
  it("hides the entry from the menu, and Settings brings it back", async () => {
    await navigateToFirstSteps();
    await (await $("#first-steps-hide")).click();
    await (await $("#nav-first-steps")).waitForExist({ timeout: 10000, reverse: true });

    await navigateToFirstSteps();
    await (await $("#nav-first-steps")).waitForExist({ timeout: 10000 });
  });
});
