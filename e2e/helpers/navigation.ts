import { $ } from "@wdio/globals";
import { waitForGone } from "./gone";

/** Navigates to the Assets page and waits for the Add Asset FAB to confirm the route is active. */
export async function navigateToAssets(): Promise<void> {
  const nav = await $("#nav-assets");
  await nav.waitForExist({ timeout: 15000 });
  await nav.click();
  const fab = await $("#fab-add-asset");
  await fab.waitForExist({ timeout: 10000 });
}

/**
 * Round-trips through the Assets page so the Accounts component remounts and
 * re-fetches, picking up any IPC-seeded accounts added after the initial load.
 * Leaves the Accounts list active (its FAB is the route-ready signal).
 */
export async function navigateToAccounts(): Promise<void> {
  const assetsNav = await $("#nav-assets");
  await assetsNav.waitForExist({ timeout: 15000 });
  await assetsNav.click();
  await $("#fab-add-asset").waitForExist({ timeout: 10000 });

  const accountsNav = await $("#nav-accounts");
  await accountsNav.waitForExist({ timeout: 10000 });
  await accountsNav.click();
  await $("#fab-add-account").waitForExist({ timeout: 10000 });
}

/**
 * Opens an account's details view from the Accounts table, selecting the row by
 * its stable `id` (E1/E4). Clicks the name cell (first column) rather than the
 * `<tr>` — the row centre overlaps action buttons that stopPropagation; the name
 * cell bubbles to the row's onClick. Assumes `navigateToAccounts()` ran first.
 * Waits for the header Performance button (PRF-010), present on every account
 * details view.
 */
export async function navigateToAccountDetails(accountId: string): Promise<void> {
  const nameCell = await $(`#account-row-${accountId} td:first-child`);
  await nameCell.waitForExist({ timeout: 10000 });
  await nameCell.click();
  await $("#account-details-performance").waitForExist({ timeout: 10000 });
}

/**
 * Opens the Settings dialog on one of its sections, the way a user does: the sidebar
 * button (`#nav-settings`), then the section.
 */
async function openSettingsSection(section: "general" | "prices" | "your_data"): Promise<void> {
  const settingsNav = await $("#nav-settings");
  await settingsNav.waitForExist({ timeout: 15000 });
  await settingsNav.click();
  const sectionButton = await $(`#settings-section-${section}`);
  await sectionButton.waitForExist({ timeout: 10000 });
  await sectionButton.click();
}

/** Opens Settings on General, waiting for the portfolio's country to be read (#505). */
export async function navigateToGeneral(): Promise<WebdriverIO.Element> {
  await openSettingsSection("general");
  const country = await $("#settings-portfolio-country");
  await country.waitForExist({ timeout: 10000 });
  return country;
}

/** Opens the first steps from the drawer, brought back from Settings › General if it left (#1030). */
export async function navigateToFirstSteps(): Promise<void> {
  await navigateToAccounts();
  const entry = await $("#nav-first-steps");
  if (await entry.isExisting()) {
    await entry.click();
  } else {
    await navigateToGeneral();
    const show = await $("#settings-show-first-steps");
    await show.scrollIntoView({ block: "center" });
    await show.waitForClickable({ timeout: 10000 });
    await show.click();
  }
  await (await $("#first-steps")).waitForExist({ timeout: 10000 });
  await (await $("#first-steps-progress")).waitForExist({ timeout: 10000 });
}

/** Opens Settings on Prices, waiting for the scheduled fetch to show. */
export async function navigateToSettings(): Promise<void> {
  await openSettingsSection("prices");
  const toggle = await $("#scheduled-fetch-toggle");
  await toggle.waitForExist({ timeout: 10000 });
}

/** Opens Settings on Your data, waiting for the demo's entry to show. */
export async function navigateToYourData(): Promise<void> {
  await openSettingsSection("your_data");
  await $("#settings-open-demo").waitForExist({ timeout: 10000 });
}

/** Closes the Settings dialog, which covers everything under it. */
export async function closeSettings(): Promise<void> {
  const close = await $("#settings-close");
  await close.waitForExist({ timeout: 10000 });
  await close.click();
  await waitForGone("#settings-close", 10000);
}

/**
 * Clicks an Account Details header record action by its stable id
 * (`add-menu-open-balance`, `add-menu-dividend`, `add-menu-free-shares`). These are
 * direct big square buttons (#864's mock). Cash
 * Deposit/Withdraw are NOT here — they live on the always-present cash row's
 * actions (CSH-019).
 */
export async function clickHeaderAction(actionId: string): Promise<void> {
  const btn = await $(`#${actionId}`);
  await btn.waitForExist({ timeout: 15000 });
  await btn.click();
}

/**
 * Clicks an action of a holding's or the cash line's named list, by its stable id: opens the
 * row's list, and its folded group when the action is in it (`isRare`).
 */
export async function clickRowListAction(
  assetId: string,
  actionId: string,
  isRare = false,
): Promise<void> {
  const list = await $(`#action-more-${assetId}`);
  await list.waitForClickable({ timeout: 10000 });
  await list.click();
  if (isRare) {
    const group = await $(`#action-more-${assetId}-more`);
    await group.waitForClickable({ timeout: 8000 });
    await group.click();
  }
  const action = await $(`#${actionId}-${assetId}`);
  await action.waitForClickable({ timeout: 8000 });
  await action.click();
}
