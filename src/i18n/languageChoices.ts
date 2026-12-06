/** The window's language as chosen: the system's ("auto"), or one of the three. */
export type LanguageChoice = "auto" | "en" | "fr" | "de";

/** The language choices Settings and the welcome offer, in this order, with their labels. */
export const LANGUAGE_CHOICES: { value: LanguageChoice; labelKey: string }[] = [
  { value: "auto", labelKey: "settings.language_auto" },
  { value: "en", labelKey: "settings.language_en" },
  { value: "fr", labelKey: "settings.language_fr" },
  { value: "de", labelKey: "settings.language_de" },
];
