/**
 * E2E — the welcome (#505), through the real window and the real commands: reopened from
 * Settings › General, started from with Germany as the portfolio country, the country read
 * back in Settings; France is put back afterwards, whatever failed, for the specs that follow.
 *
 * Spec rules covered: ACC-041A (ACC-041A-E1, ACC-041A-E2), ACC-041B.
 */
import assert from "node:assert";
import { $, browser } from "@wdio/globals";
import { dismissLeftoverModal } from "../helpers/modal";
import { closeSettings, navigateToAccounts, navigateToGeneral } from "../helpers/navigation";
import { waitForSelectValue } from "../helpers/react";
import { captureScreen } from "../helpers/screenshot";

describe("the welcome", () => {
  beforeEach(async () => {
    await dismissLeftoverModal();
  });

  // ACC-041B — the country is set from Settings too: France again, as the other specs expect.
  after(async () => {
    await dismissLeftoverModal();
    const country = await navigateToGeneral();
    if ((await country.getValue()) !== "FR") {
      await country.selectByAttribute("value", "FR");
      await browser.waitUntil(async () => (await country.isEnabled()) === true, {
        timeout: 10000,
      });
      await closeSettings();
      await waitForSelectValue(await navigateToGeneral(), "FR");
    }
    await closeSettings();
  });

  it("reads France for a portfolio that never set its country", async () => {
    await navigateToAccounts();
    await waitForSelectValue(await navigateToGeneral(), "FR");
    await closeSettings();
  });

  it("starts the portfolio with the country chosen, read back in Settings", async () => {
    await navigateToAccounts();
    await navigateToGeneral();

    // #505 — "Open the welcome" closes Settings and opens the welcome over the window.
    // At the foot of General, under the fold of the dialog's scrolling column.
    const openWelcome = await $("#settings-open-welcome");
    await openWelcome.scrollIntoView({ block: "center" });
    await openWelcome.waitForClickable({ timeout: 10000 });
    await openWelcome.click();
    const welcome = await $("#welcome");
    await welcome.waitForExist({ timeout: 10000 });
    await (await $("#settings-close")).waitForExist({ timeout: 10000, reverse: true });
    await captureScreen("welcome");

    // ACC-041A-E2 — starting, Germany chosen as the portfolio's country.
    await (await $("#welcome-start")).click();
    const welcomeCountry = await $("#welcome-country");
    await welcomeCountry.waitForExist({ timeout: 10000 });
    await waitForSelectValue(welcomeCountry, "FR");
    await welcomeCountry.selectByAttribute("value", "DE");
    await captureScreen("welcome-essentials");
    await (await $("#welcome-continue")).click();
    await welcome.waitForExist({ timeout: 10000, reverse: true });
    await (await $("#nav-accounts")).waitForExist({ timeout: 10000 });

    // ACC-041A-E2 — Settings › General shows Germany.
    await waitForSelectValue(await navigateToGeneral(), "DE");
    assert.strictEqual(await (await $("#settings-portfolio-country-error")).isExisting(), false);
    await closeSettings();
  });
});
