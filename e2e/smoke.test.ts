import assert from "node:assert";
import { $, browser } from "@wdio/globals";

describe("smoke", () => {
  it("app launches and shell is visible", async () => {
    // The sidebar is always rendered on initial load regardless of route or
    // update availability. The "Accounts" nav button is a BASE_NAV_ITEM
    // (never gated by import.meta.env.DEV) with aria-label driven by
    // t("nav.accounts") → "Accounts" in en/common.json.
    const accountsNav = await $("#nav-accounts");
    await accountsNav.waitForExist({ timeout: 15000 });
  });

  // #656 — the window runs its own scripts alone: one written into the page does not run.
  it("refuses a script written into the page", async () => {
    await $("#nav-accounts").waitForExist({ timeout: 15000 });
    const ran = await browser.execute(() => {
      const script = document.createElement("script");
      script.textContent = 'document.documentElement.dataset.written = "ran"';
      document.head.append(script);
      script.remove();
      return document.documentElement.dataset.written ?? "refused";
    });
    assert.strictEqual(ran, "refused");
  });
});
