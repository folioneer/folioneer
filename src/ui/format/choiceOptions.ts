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
 * ACC-041E — the portfolio's country choices, in the core's order, each by its name in the
 * window's language ("Germany"), the code alone when it has none.
 */
export function countryChoiceOptions(
  choices: string[],
  language: string,
): { value: string; label: string }[] {
  const names = new Intl.DisplayNames([language], { type: "region" });
  return choices.map((code) => ({ value: code, label: names.of(code) ?? code }));
}
