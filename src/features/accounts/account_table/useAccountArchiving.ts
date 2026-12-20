import { type MouseEvent, useCallback, useState } from "react";
import type { AccountSummary } from "@/bindings";
import type { I18nMessage } from "@/ui/format/i18n";
import { useAccounts } from "../useAccounts";

/**
 * ACC-060 / ACC-063 — a row's archiving, confirmed first, and its unarchiving, done at once.
 * A refused archiving stays in its dialog; a refused unarchiving goes to `onError`.
 */
export function useAccountArchiving(onError: (error: I18nMessage | null) => void) {
  const { archiveAccount, unarchiveAccount } = useAccounts();
  const [asked, setAsked] = useState<{ id: string; name: string } | null>(null);
  const [error, setError] = useState<I18nMessage | null>(null);

  const ask = useCallback(
    (e: MouseEvent, { id, name }: AccountSummary) => {
      e.stopPropagation();
      onError(null);
      setError(null);
      setAsked({ id, name });
    },
    [onError],
  );

  const cancel = useCallback(() => {
    setAsked(null);
    setError(null);
  }, []);

  const confirm = useCallback(async () => {
    if (!asked) return;
    setError(null);
    const result = await archiveAccount(asked.id);
    if (result.error) setError(result.error);
    else setAsked(null);
  }, [asked, archiveAccount]);

  const unarchive = useCallback(
    async (e: MouseEvent, { id }: AccountSummary) => {
      e.stopPropagation();
      onError((await unarchiveAccount(id)).error);
    },
    [onError, unarchiveAccount],
  );

  return { asked, error, ask, cancel, confirm, unarchive };
}
