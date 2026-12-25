import { useTranslation } from "react-i18next";

/** The headings of the accounts table (ACC-008); none sorts it. */
export function AccountTableHead({ readOnly }: { readOnly: boolean }) {
  const { t } = useTranslation();
  const heading = "m3-th cursor-default hover:bg-m3-surface-container-low";
  return (
    <thead className="sticky top-0 bg-m3-surface-container z-10">
      <tr>
        <th className={heading} scope="col">
          {t("account.column_name")}
        </th>
        <th id="account-column-bank" className={heading} scope="col">
          {t("account.column_bank_name")}
        </th>
        <th className={heading} scope="col">
          {t("account.column_wrapper")}
        </th>
        <th className={heading} scope="col">
          {t("account.column_holder")}
        </th>
        <th id="account-column-global-value" className={`${heading} text-right`} scope="col">
          {t("account.column_global_value")}
        </th>
        <th id="account-column-unrealized-pnl" className={`${heading} text-right`} scope="col">
          {t("account.column_unrealized_pnl")}
        </th>
        <th id="account-column-ytd-pct" className={`${heading} text-right`} scope="col">
          {t("account.column_ytd_performance")}
        </th>
        {!readOnly && (
          <th className={`${heading} text-right`} scope="col">
            {t("account.column_actions")}
          </th>
        )}
      </tr>
    </thead>
  );
}
