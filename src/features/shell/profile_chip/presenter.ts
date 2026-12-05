import type { Profile } from "@/bindings";

/**
 * PFL-011 — a profile's name as the chip shows it: the default profile has none until named,
 * and reads as `defaultName` (the window's language). Pure.
 */
export function chipProfileName(profile: Profile | null, defaultName: string): string {
  return profile?.name ?? defaultName;
}

/**
 * The menu item a key moves the focus to, among `count` items with item `at` focused (-1:
 * none): Down and Up step and wrap, Home and End reach the first and the last. `null` for
 * any other key, or an empty menu. Pure.
 */
export function menuItemForKey(key: string, at: number, count: number): number | null {
  if (count === 0) return null;
  switch (key) {
    case "ArrowDown":
      return at + 1 >= count ? 0 : at + 1;
    case "ArrowUp":
      return at <= 0 ? count - 1 : at - 1;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}
