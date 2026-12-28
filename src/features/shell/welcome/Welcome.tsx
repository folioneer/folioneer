import { Bot, Eye, Rocket } from "lucide-react";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { GuideLink } from "@/features/problem_report";
import { LANGUAGE_CHOICES, type LanguageChoice } from "@/i18n/languageChoices";
import { Button } from "@/ui/components/button/Button";
import { SelectField } from "@/ui/components/field/SelectField";
import { countryChoiceOptions, currencyChoiceOptions } from "@/ui/format/choiceOptions";
import { BrandMark } from "../BrandMark";
import { useWelcome } from "./useWelcome";

interface WelcomeProps {
  /** Skipped or started from: the welcome is answered on this computer. */
  onAnswered: () => void;
  /** The demo opens: the welcome closes, unanswered. */
  onDemo: () => void;
}

/**
 * #505 (the validated mock) — over the whole window, on the startup screen's backdrop: the
 * demo or "Start my portfolio", then the three settings to start with. Stable ids per F25:
 * `welcome`, `welcome-explore-demo`, `welcome-start`, `welcome-skip`, `welcome-guide`,
 * `welcome-guide-error`, `welcome-agent`, `welcome-language`, `welcome-country`, `welcome-currency`,
 * `welcome-back`, `welcome-continue`, `welcome-error`.
 */
export function Welcome({ onAnswered, onDemo }: WelcomeProps) {
  const { t, i18n } = useTranslation();
  const w = useWelcome(onAnswered, onDemo);
  // Keyboard focus starts in the welcome, again at each step, not on the window behind it.
  const panel = useRef<HTMLDivElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: the step is the trigger
  useEffect(() => {
    panel.current?.focus();
  }, [w.step]);

  return (
    <div
      id="welcome"
      ref={panel}
      tabIndex={-1}
      role="dialog"
      aria-modal="true"
      aria-labelledby="welcome-title"
      className="fixed inset-0 z-50 overflow-auto flex items-center justify-center bg-m3-surface outline-none"
    >
      {/* "Folioneer" is the fixed product brand name — intentionally not i18n'd */}
      <span
        aria-hidden="true"
        className="pointer-events-none select-none absolute font-bold tracking-tight text-m3-primary opacity-[0.06] -rotate-12 whitespace-nowrap text-[220px]"
      >
        Folioneer
      </span>
      <div className="relative flex flex-col items-center gap-6 p-8 max-w-3xl w-full">
        <BrandMark size={w.step === "choose" ? "lg" : "md"} />
        {w.step === "choose" ? (
          <>
            <div className="flex flex-col items-center gap-2 text-center">
              <h1 id="welcome-title" className="text-2xl font-semibold text-m3-on-surface">
                {t("welcome.title")}
              </h1>
              <p className="max-w-md text-m3-on-surface-variant">{t("welcome.subtitle")}</p>
            </div>
            <div className="flex flex-wrap justify-center gap-6">
              {w.demoOffered && (
                <button
                  id="welcome-explore-demo"
                  type="button"
                  disabled={w.busy}
                  onClick={() => void w.exploreDemo()}
                  className="flex w-80 flex-col items-start gap-3 rounded-3xl bg-m3-surface-container-high p-6 text-left shadow-elevation-1 hover:enabled:shadow-elevation-2 disabled:opacity-60"
                >
                  <span className="flex h-12 w-12 items-center justify-center rounded-xl bg-m3-tertiary-container text-m3-on-tertiary-container">
                    <Eye size={22} aria-hidden="true" />
                  </span>
                  <span className="text-lg font-semibold text-m3-on-surface">
                    {t("welcome.demo_title")}
                  </span>
                  <span className="text-sm text-m3-on-surface-variant">
                    {t("welcome.demo_text")}
                  </span>
                </button>
              )}
              <button
                id="welcome-start"
                type="button"
                disabled={w.busy}
                onClick={w.start}
                className="flex w-80 flex-col items-start gap-3 rounded-3xl bg-m3-primary p-6 text-left shadow-elevation-1 hover:enabled:shadow-elevation-2 disabled:opacity-60"
              >
                <span className="flex h-12 w-12 items-center justify-center rounded-xl bg-m3-on-primary/15 text-m3-on-primary">
                  <Rocket size={22} aria-hidden="true" />
                </span>
                <span className="text-lg font-semibold text-m3-on-primary">
                  {t("welcome.start_title")}
                </span>
                <span className="text-sm text-m3-on-primary/85">{t("welcome.start_text")}</span>
              </button>
            </div>
            {/* #1556 — an option to know of, with nothing to press: not everyone has an agent. */}
            <p
              id="welcome-agent"
              className="flex max-w-xl items-start gap-3 text-sm text-m3-on-surface-variant"
            >
              <Bot size={20} aria-hidden="true" className="mt-0.5 shrink-0 text-m3-primary" />
              <span>{t("welcome.agent_text")}</span>
            </p>
            <Button id="welcome-skip" variant="ghost" onClick={w.skip} disabled={w.busy}>
              {t("welcome.skip")}
            </Button>
            <GuideLink id="welcome-guide" />
          </>
        ) : (
          <section className="flex w-full max-w-lg flex-col gap-4 rounded-3xl bg-m3-surface-container-high p-8 shadow-elevation-1">
            <div className="flex flex-col gap-1">
              <h1 id="welcome-title" className="text-xl font-semibold text-m3-on-surface">
                {t("welcome.essentials_title")}
              </h1>
              <p className="text-sm text-m3-on-surface-variant">{t("welcome.essentials_text")}</p>
            </div>
            <SelectField
              id="welcome-language"
              label={t("settings.language_label")}
              value={w.language}
              onChange={(event) => w.setLanguage(event.target.value as LanguageChoice)}
              options={LANGUAGE_CHOICES.map(({ value, labelKey }) => ({
                value,
                label: t(labelKey),
              }))}
            />
            {w.country !== null && (
              <div className="flex flex-col gap-1">
                <SelectField
                  id="welcome-country"
                  label={t("settings.portfolio_country_label")}
                  value={w.country}
                  onChange={(event) => w.setCountry(event.target.value)}
                  options={countryChoiceOptions(w.countries, i18n.language)}
                  aria-describedby="welcome-country-help"
                />
                <span id="welcome-country-help" className="text-xs text-m3-on-surface-variant">
                  {t("settings.portfolio_country_help")}
                </span>
              </div>
            )}
            {w.currency !== null && (
              <div className="flex flex-col gap-1">
                <SelectField
                  id="welcome-currency"
                  label={t("settings.reference_currency_label")}
                  value={w.currency}
                  onChange={(event) => w.setCurrency(event.target.value)}
                  options={currencyChoiceOptions(w.currencies, i18n.language)}
                  aria-describedby="welcome-currency-help"
                />
                <span id="welcome-currency-help" className="text-xs text-m3-on-surface-variant">
                  {t("settings.reference_currency_help")}
                </span>
              </div>
            )}
            <div className="flex flex-wrap items-center justify-between gap-3 pt-2">
              <Button id="welcome-back" variant="ghost" onClick={w.back} disabled={w.busy}>
                {t("welcome.back")}
              </Button>
              <Button
                id="welcome-continue"
                onClick={() => void w.continueToFirstSteps()}
                disabled={w.busy || w.country === null || w.currency === null}
                loading={w.busy}
              >
                {t("welcome.continue")}
              </Button>
            </div>
          </section>
        )}
        {w.errorKey && (
          <p id="welcome-error" role="alert" className="text-sm text-m3-error">
            {t(w.errorKey)}
          </p>
        )}
      </div>
    </div>
  );
}
