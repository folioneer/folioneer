/**
 * FXR-127 — the reference currency's choices as the window names them: "CHF — Swiss franc",
 * the name in the window's language, the code alone when it has none.
 */
export function currencyChoiceOptions(
  choices: string[],
  language: string,
): { value: string; label: string }[] {
  const names = new Intl.DisplayNames([language], { type: "currency" });
  return choices.map((code) => {
    const name = names.of(code);
    return { value: code, label: name && name !== code ? `${code} — ${name}` : code };
  });
}

/**
 * ACC-041E — the portfolio's country choices, in the order given, each by its name in the
 * window's language ("Germany"), the code alone when it has none.
 */
export function countryChoiceOptions(
  choices: string[],
  language: string,
): { value: string; label: string }[] {
  const names = new Intl.DisplayNames([language], { type: "region" });
  return choices.map((code) => ({ value: code, label: names.of(code) ?? code }));
}

/**
 * ACC-045 (ADR-027) — the countries in the order the account form and Settings offer them:
 * `first` (the portfolio's), then `listed` (the countries with a list of their own, in the
 * lists' order), then the others in the order given (the core's, by code, ACC-040).
 */
export function countriesInFormOrder(
  countries: string[],
  first: string,
  listed: (string | null)[],
): string[] {
  const head = [first, ...listed].filter(
    (country, index, all): country is string => country !== null && all.indexOf(country) === index,
  );
  return [...head, ...countries.filter((country) => !head.includes(country))];
}
