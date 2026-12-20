const SHOW_ARCHIVED_ACCOUNTS_KEY = "show_archived_accounts";

/** Whether the list of accounts shows the archived ones; off until chosen. */
export function getShowArchivedAccounts(): boolean {
  return localStorage.getItem(SHOW_ARCHIVED_ACCOUNTS_KEY) === "true";
}

/** Remembers whether the list of accounts shows the archived ones. */
export function setShowArchivedAccounts(shown: boolean): void {
  localStorage.setItem(SHOW_ARCHIVED_ACCOUNTS_KEY, String(shown));
}
