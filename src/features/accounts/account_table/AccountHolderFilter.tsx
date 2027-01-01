import { useTranslation } from "react-i18next";
import { ChoiceChip } from "@/ui/components/chip/ChoiceChip";

interface AccountHolderFilterProps {
  holders: string[];
  /** The holder whose accounts are shown; none for all. */
  holder: string | null;
  onChoose: (holder: string | null) => void;
}

/** ACC-051 (#769, the validated mock) — show one holder's accounts, from two holders on (#1550). */
export function AccountHolderFilter({ holders, holder, onChoose }: AccountHolderFilterProps) {
  const { t } = useTranslation();
  if (holders.length < 2 && holder === null) return null;
  return (
    <div id="account-holder-filter" className="mb-3 flex items-center gap-2 px-2">
      <span className="text-sm text-m3-on-surface-variant">{t("account.filter_holder")}</span>
      {[null, ...holders].map((name, index) => (
        <ChoiceChip
          key={name ?? ""}
          id={name === null ? "account-holder-filter-all" : `account-holder-filter-${index}`}
          label={name ?? t("account.filter_all")}
          chosen={holder === name}
          onChoose={() => onChoose(name)}
        />
      ))}
    </div>
  );
}
