import { $, browser } from "@wdio/globals";

/**
 * Waits until the element `selector` shows `figure` (written with a point, as "700.00"), in
 * either number format — the app follows the display language. `what` names it in the
 * failure message.
 */
export async function waitForFigure(selector: string, figure: string, what: string): Promise<void> {
  await browser.waitUntil(
    async () => {
      const element = await $(selector);
      if (!(await element.isExisting())) return false;
      const text = await element.getText();
      return text.includes(figure) || text.includes(figure.replace(".", ","));
    },
    { timeout: 8000, timeoutMsg: `${what}: ${figure} never showed in ${selector}` },
  );
}
