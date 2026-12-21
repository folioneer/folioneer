import { useCallback, useEffect, useMemo, useState } from "react";
import { logger } from "@/lib/logger";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import { countriesInFormOrder } from "@/ui/format/choiceOptions";
import type { I18nMessage } from "@/ui/format/i18n";
import { getWrapperLists, setPortfolioCountry } from "../gateway";
import { referenceCurrencyErrorToI18n } from "../shared/presenter";

export interface UsePortfolioCountryResult {
  /** The portfolio's country; null until read. */
  country: string | null;
  /** ACC-041E / ACC-045 — the countries it may be set to, in the account form's order. */
  choices: string[];
  /** True while a choice is stored: no second choice. */
  isBusy: boolean;
  /** A failed read or choice; the country reverts on a failed choice. */
  error: I18nMessage | null;
  choose: (country: string) => Promise<void>;
  /** DEM-020 — the demo is open: the portfolio's settings are not changed in it. */
  readOnly: boolean;
}

/**
 * ACC-041A to ACC-041E — the Settings choice of the portfolio's country: read with its choices
 * from the wrapper lists; a choice is stored at once, the previous country back on a refusal.
 */
export function usePortfolioCountry(): UsePortfolioCountryResult {
  const readOnly = useAppStore(selectDemoOpen);
  const [country, setCountry] = useState<string | null>(null);
  // The countries and those with wrappers, as read; ordered from the country in use.
  const [lists, setLists] = useState<{ countries: string[]; listed: (string | null)[] } | null>(
    null,
  );
  const [isBusy, setIsBusy] = useState(false);
  const [error, setError] = useState<I18nMessage | null>(null);

  useEffect(() => {
    let mounted = true;
    void (async () => {
      const result = await getWrapperLists();
      if (!mounted) return;
      if (result.status === "ok") {
        const { countries, portfolio_country, wrappers } = result.data;
        setCountry(portfolio_country);
        setLists({ countries, listed: wrappers.map((wrapper) => wrapper.country) });
      } else {
        logger.error("[usePortfolioCountry] reading the portfolio's country failed", {
          code: result.error.code,
        });
        // The lists are the application's own: only the stored country can fail to read.
        setError({ key: "error.DatabaseError" });
      }
    })();
    return () => {
      mounted = false;
    };
  }, []);

  const choose = useCallback(
    async (next: string) => {
      const prior = country;
      setIsBusy(true);
      setError(null);
      setCountry(next);
      const result = await setPortfolioCountry(next);
      setIsBusy(false);
      if (result.status === "error") {
        setCountry(prior);
        setError(referenceCurrencyErrorToI18n(result.error));
      }
    },
    [country],
  );

  // ACC-045 — the list follows the country in use: the one chosen at once, the previous one
  // back on a refusal.
  const choices = useMemo(
    () =>
      lists === null || country === null
        ? []
        : countriesInFormOrder(lists.countries, country, lists.listed),
    [lists, country],
  );

  return { country, choices, isBusy, error, choose, readOnly };
}
