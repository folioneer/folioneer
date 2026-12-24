import { useCallback, useEffect, useState } from "react";
import {
  getClosedSectionOpen,
  setClosedSectionOpen as persistClosedSectionOpen,
} from "@/lib/closedSectionStorage";

/** ACD-048 — whether the closed positions of the account's page are unfolded, and the toggle. */
export function useClosedSection(accountId: string) {
  // ACD-048 — closed positions section is collapsible; fold state is remembered per account.
  const [closedSectionOpen, setClosedSectionOpen] = useState(() => getClosedSectionOpen(accountId));

  // Restore the remembered fold state when switching to another account without a remount.
  useEffect(() => {
    setClosedSectionOpen(getClosedSectionOpen(accountId));
  }, [accountId]);

  const toggleClosedSection = useCallback(() => {
    const next = !closedSectionOpen;
    setClosedSectionOpen(next);
    persistClosedSectionOpen(accountId, next);
  }, [accountId, closedSectionOpen]);

  return { closedSectionOpen, toggleClosedSection };
}
