const KEY_PREFIX = "account_order_";

/** The accounts of a profile in the order the user gave them, by id; none until one is moved. */
export function getAccountOrder(profileId: string): string[] {
  const stored = localStorage.getItem(`${KEY_PREFIX}${profileId}`);
  if (stored === null) return [];
  try {
    const order: unknown = JSON.parse(stored);
    return Array.isArray(order) ? order.filter((id) => typeof id === "string") : [];
  } catch {
    return [];
  }
}

/** Remembers the order the user gave the accounts of a profile, on this computer. */
export function setAccountOrder(profileId: string, accountIds: string[]): void {
  localStorage.setItem(`${KEY_PREFIX}${profileId}`, JSON.stringify(accountIds));
}
