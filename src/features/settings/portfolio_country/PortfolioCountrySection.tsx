import { useTranslation } from "react-i18next";
import { SelectField } from "@/ui/components/field/SelectField";
import { countryChoiceOptions } from "@/ui/format/choiceOptions";
import { usePortfolioCountry } from "./usePortfolioCountry";

/**
 * ACC-041A — Settings section: the portfolio's country, which an account without its own
 * takes, and its help line (#505's mock). Stable ids per F25: `settings-portfolio-country`,
 * `settings-portfolio-country-error`.
 */
export function PortfolioCountrySection() {
  const { t, i18n } = useTranslation();
  const { country, choices, isBusy, error, choose, readOnly } = usePortfolioCountry();

  return (
    <section className="flex flex-col gap-2">
      {country !== null && (
        <SelectField
          id="settings-portfolio-country"
          label={t("settings.portfolio_country_label")}
          value={country}
          disabled={isBusy || readOnly}
          onChange={(event) => void choose(event.target.value)}
          options={countryChoiceOptions(choices, i18n.language)}
          aria-describedby="settings-portfolio-country-help"
        />
      )}
      <span id="settings-portfolio-country-help" className="text-xs text-m3-on-surface-variant">
        {t("settings.portfolio_country_help")}
      </span>
      {error && (
        <span id="settings-portfolio-country-error" role="alert" className="text-xs text-m3-error">
          {t(error.key, error.vars)}
        </span>
      )}
    </section>
  );
}
