import { useCallback, useState } from "react";
import { applyLanguageChoice, currentLanguageChoice } from "@/i18n/config";
import type { LanguageChoice } from "@/i18n/languageChoices";
import { getAutoFetch, setAutoFetch } from "@/lib/autoFetchStorage";
import { getAutoRecordPrice, setAutoRecordPrice } from "@/lib/autoRecordPriceStorage";

export function useSettings() {
  const [currentChoice, setCurrentChoice] = useState<LanguageChoice>(currentLanguageChoice);

  const [autoRecordPrice, setAutoRecordPriceState] = useState<boolean>(() => getAutoRecordPrice());
  const [autoFetch, setAutoFetchState] = useState<boolean>(() => getAutoFetch());

  const setLanguage = useCallback((choice: LanguageChoice) => {
    setCurrentChoice(choice);
    applyLanguageChoice(choice);
  }, []);

  const toggleAutoRecordPrice = useCallback(() => {
    setAutoRecordPriceState((current) => {
      const next = !current;
      setAutoRecordPrice(next);
      return next;
    });
  }, []);

  const toggleAutoFetch = useCallback(() => {
    setAutoFetchState((current) => {
      const next = !current;
      setAutoFetch(next);
      return next;
    });
  }, []);

  return {
    currentChoice,
    setLanguage,
    autoRecordPrice,
    toggleAutoRecordPrice,
    autoFetch,
    toggleAutoFetch,
  };
}
