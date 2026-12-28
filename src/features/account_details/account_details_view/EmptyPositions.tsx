import { useTranslation } from "react-i18next";

interface EmptyPositionsProps {
  isAllClosed: boolean;
  readOnly: boolean;
  /** Visible width of the content area; 0 until it has been measured. */
  width: number;
}

/**
 * ACD-034 / CSH-098 — the message of an account that holds no position; its cash is none.
 * As wide as the window and in view while the table beside it scrolls sideways.
 */
export function EmptyPositions({ isAllClosed, readOnly, width }: EmptyPositionsProps) {
  const { t } = useTranslation();
  return (
    <div
      id="holdings-empty"
      className="sticky left-0 flex w-full flex-col items-center justify-center gap-2 px-6 py-8 text-center text-m3-on-surface-variant"
      style={width === 0 ? undefined : { width }}
    >
      <p className="italic">
        {t(isAllClosed ? "account_details.empty_all_closed" : "account_details.empty_no_positions")}
      </p>
      {!isAllClosed && !readOnly && (
        <p className="max-w-prose text-sm">
          {t("account_details.empty_no_positions_hint", {
            position: t("account_details.action_open_balance"),
            transaction: t("account_details.add_transaction"),
          })}
        </p>
      )}
    </div>
  );
}
