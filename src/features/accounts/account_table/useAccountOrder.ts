import { useCallback, useMemo, useState } from "react";
import type { AccountSummary } from "@/bindings";
import { getAccountOrder, setAccountOrder } from "@/lib/accountOrderStorage";
import { useAppStore } from "@/lib/store";

const byName = (a: AccountSummary, b: AccountSummary) =>
  a.name.toLowerCase().localeCompare(b.name.toLowerCase());

/** ACC-007, ACC-007A — `accounts` as `order` lists them, then those it does not hold, by name. */
function inOrder(accounts: AccountSummary[], order: string[]): AccountSummary[] {
  const places = new Map(order.map((id, place) => [id, place]));
  const placeOf = ({ id }: AccountSummary) => places.get(id) ?? order.length;
  return [...accounts].sort((a, b) => placeOf(a) - placeOf(b) || byName(a, b));
}

/**
 * ACC-007C — every account's id once `id` is put just under `above` among those `shown`, or first
 * without one: moved down, right after `above`; moved up, right before the one it is put above.
 * Null when it stays where it is.
 */
function moved(all: string[], shown: string[], id: string, above: string | null): string[] | null {
  const others = shown.filter((one) => one !== id);
  const from = shown.indexOf(id);
  const to = above === null ? 0 : others.indexOf(above) + 1;
  if (from === to) return null;
  const isDown = to > from;
  const neighbour = others[isDown ? to - 1 : to];
  if (neighbour === undefined) return null;
  const rest = all.filter((one) => one !== id);
  const at = rest.indexOf(neighbour) + (isDown ? 1 : 0);
  return [...rest.slice(0, at), id, ...rest.slice(at)];
}

/** The accounts in the order the user gives them, kept on this computer for each profile. */
export function useAccountOrder(summaries: AccountSummary[]) {
  // The catalog may not hold an account just created yet: any one it holds tells the profile.
  const listed = useMemo(() => new Set(summaries.map(({ id }) => id)), [summaries]);
  const profileId = useAppStore(
    (state) => state.accounts.find(({ id }) => listed.has(id))?.profile_id,
  );
  const [latest, setLatest] = useState<{ profileId: string; order: string[] } | null>(null);

  const ordered = useMemo(() => {
    if (profileId === undefined) return inOrder(summaries, []);
    const order = latest?.profileId === profileId ? latest.order : getAccountOrder(profileId);
    return inOrder(summaries, order);
  }, [summaries, profileId, latest]);

  /** Puts `id` just under `above` among the accounts `shown`, or first without one. */
  const move = useCallback(
    (id: string, above: string | null, shown: string[]) => {
      if (profileId === undefined) return;
      const all = ordered.map((account) => account.id);
      const order = moved(all, shown, id, above);
      if (order === null) return;
      setAccountOrder(profileId, order);
      setLatest({ profileId, order });
    },
    [ordered, profileId],
  );

  /** `canMove` — the profile is known: without it no order is kept. */
  return { ordered, move, canMove: profileId !== undefined };
}
