import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { applyLanguageChoice, currentLanguageChoice, resolveBrowserLang } from "@/i18n/config";
import type { LanguageChoice } from "@/i18n/languageChoices";
import { logger } from "@/lib/logger";
import { useAppStore } from "@/lib/store";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { countriesInFormOrder } from "@/ui/format/choiceOptions";
import {
  backfillCurrencyRateHistory,
  getReferenceCurrency,
  getWrapperLists,
  openDemo,
  setPortfolioCountry,
  setReferenceCurrency,
} from "../gateway";
import { rateHistoryErrorKey, welcomeErrorKey } from "./presenter";

export type WelcomeStep = "choose" | "essentials";

export interface UseWelcomeResult {
  step: WelcomeStep;
  /** Owner, 2026-12-06 — the demo is offered when the system's language is French and a
   * demo exists for the portfolio's country (DEM-011). */
  demoOffered: boolean;
  /** The three settings, null until read. */
  language: LanguageChoice;
  country: string | null;
  countries: string[];
  currency: string | null;
  currencies: string[];
  setLanguage: (choice: LanguageChoice) => void;
  setCountry: (country: string) => void;
  setCurrency: (currency: string) => void;
  /** True while the demo opens or the settings are written. */
  busy: boolean;
  /** The i18n key of what failed: a demo that did not open, a setting refused. */
  errorKey: string | null;
  exploreDemo: () => Promise<void>;
  start: () => void;
  back: () => void;
  continueToFirstSteps: () => Promise<void>;
  skip: () => void;
}

/**
 * #505 — the welcome: the demo or "Start my portfolio", then three settings written only on
 * Continue, each through its own rules (nothing set unconfirmed). `onAnswered` records the
 * welcome as answered on this computer; `onDemo` closes it while the demo opens.
 */
export function useWelcome(onAnswered: () => void, onDemo: () => void): UseWelcomeResult {
  const navigate = useNavigate();
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const demoAvailable = useAppStore((state) => state.demo.available);
  const [step, setStep] = useState<WelcomeStep>("choose");
  const [language, setLanguage] = useState<LanguageChoice>(currentLanguageChoice);
  const [read, setRead] = useState<{ country: string; currency: string } | null>(null);
  const [country, setCountry] = useState<string | null>(null);
  const [countries, setCountries] = useState<string[]>([]);
  const [currency, setCurrency] = useState<string | null>(null);
  const [currencies, setCurrencies] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [errorKey, setErrorKey] = useState<string | null>(null);

  useEffect(() => {
    logger.info("[Welcome] mounted");
  }, []);

  useEffect(() => {
    if (step !== "essentials" || read) return;
    let mounted = true;
    void (async () => {
      const [lists, reference] = await Promise.all([getWrapperLists(), getReferenceCurrency()]);
      if (!mounted) return;
      if (lists.status === "error" || reference.status === "error") {
        logger.error("[Welcome] reading the portfolio's settings failed");
        setErrorKey("welcome.settings_unreadable");
        return;
      }
      setRead({ country: lists.data.portfolio_country, currency: reference.data.currency });
      setCountry(lists.data.portfolio_country);
      const { countries, portfolio_country, wrappers } = lists.data;
      setCountries(
        countriesInFormOrder(
          countries,
          portfolio_country,
          wrappers.map((wrapper) => wrapper.country),
        ),
      );
      setCurrency(reference.data.currency);
      setCurrencies(reference.data.choices);
    })();
    return () => {
      mounted = false;
    };
  }, [step, read]);

  const exploreDemo = useCallback(async () => {
    setBusy(true);
    setErrorKey(null);
    const result = await openDemo();
    setBusy(false);
    if (result.status === "error") {
      logger.error("[Welcome] opening the demo failed", { code: result.error.code });
      setErrorKey(welcomeErrorKey(result.error));
      return;
    }
    onDemo();
    await navigate({ to: "/accounts" });
  }, [navigate, onDemo]);

  const continueToFirstSteps = useCallback(async () => {
    if (!read || country === null || currency === null) return;
    setBusy(true);
    setErrorKey(null);
    if (country !== read.country) {
      const set = await setPortfolioCountry(country);
      if (set.status === "error") {
        setBusy(false);
        setErrorKey(welcomeErrorKey(set.error));
        return;
      }
    }
    if (currency !== read.currency) {
      const set = await setReferenceCurrency(currency);
      if (set.status === "error") {
        setBusy(false);
        setErrorKey(welcomeErrorKey(set.error));
        return;
      }
      // FXR-130, FXR-131 — the new currency's rate histories; a failed fetch keeps the choice.
      const fetched = await backfillCurrencyRateHistory();
      if (fetched.status === "error") {
        showSnackbar(t(rateHistoryErrorKey(fetched.error)), "error");
      }
    }
    if (language !== currentLanguageChoice()) applyLanguageChoice(language);
    setBusy(false);
    onAnswered();
    // #1030 — a new portfolio lands on its first steps.
    await navigate({ to: "/first-steps" });
  }, [read, country, currency, language, onAnswered, navigate, showSnackbar, t]);

  return {
    step,
    demoOffered: demoAvailable && resolveBrowserLang() === "fr",
    language,
    country,
    countries,
    currency,
    currencies,
    setLanguage,
    setCountry,
    setCurrency,
    busy,
    errorKey,
    exploreDemo,
    start: () => {
      setErrorKey(null);
      setStep("essentials");
    },
    back: () => {
      setErrorKey(null);
      setStep("choose");
    },
    continueToFirstSteps,
    skip: onAnswered,
  };
}
