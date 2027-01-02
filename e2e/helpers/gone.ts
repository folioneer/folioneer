import { $, browser } from "@wdio/globals";

/**
 * Waits until no element matches the selector, asking again each time. An element on its way out
 * can be found by the driver while the page removes it, and the lookup then fails on a stale
 * element: that counts as "not yet".
 */
export async function waitForGone(selector: string, timeout = 10000): Promise<void> {
  await browser.waitUntil(
    async () => {
      try {
        return !(await $(selector).isExisting());
      } catch {
        return false;
      }
    },
    { timeout, timeoutMsg: `${selector} must have gone` },
  );
}
