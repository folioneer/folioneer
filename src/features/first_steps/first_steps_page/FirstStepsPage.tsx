import { Bot, Check, FileUp, LineChart, Save, Wallet } from "lucide-react";
import { type ElementType, type ReactNode, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import {
  type FirstStepAction,
  type UseFirstStepsPageResult,
  useFirstStepsPage,
} from "./useFirstStepsPage";

interface StepProps {
  id: string;
  number: number;
  icon: ElementType;
  title: string;
  /** The step's text, shown while it is not done (the account's stays, as the mock shows). */
  text: ReactNode;
  done: boolean;
  keepTextWhenDone?: boolean;
  /** Shown while the step is not done, outside the demo. */
  actions: ReactNode;
}

function Step({ id, number, icon: Icon, title, text, done, keepTextWhenDone, actions }: StepProps) {
  const { t } = useTranslation();
  return (
    <li
      id={id}
      className="flex gap-4 border-b border-m3-outline-variant/40 py-4 last:border-b-0"
      data-done={done}
    >
      <span
        aria-hidden="true"
        className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-full text-sm font-semibold ${
          done
            ? "bg-m3-primary text-m3-on-primary"
            : "bg-m3-surface-container-highest text-m3-on-surface-variant"
        }`}
      >
        {done ? <Check size={18} /> : number}
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex items-center gap-2">
          <Icon size={18} className="text-m3-primary" aria-hidden="true" />
          <h2 className="text-base font-medium text-m3-on-surface">{title}</h2>
          {done && (
            <span id={`${id}-done`} className="ml-auto text-sm font-medium text-m3-primary">
              {t("first_steps.done")}
            </span>
          )}
        </div>
        {(!done || keepTextWhenDone) && (
          <p className="text-sm text-m3-on-surface-variant">{text}</p>
        )}
        {!done && actions}
      </div>
    </li>
  );
}

/**
 * #1030 (the validated mock) — "First steps": each step ticks itself from what the portfolio
 * holds (FST-010 to FST-014) and opens the screen that already does it; "Hide from the menu"
 * takes the entry out of the drawer. Stable ids per F25: `first-steps`, `first-steps-progress`,
 * `first-steps-hide`, `first-steps-{account,holdings,prices,backup}`, `first-steps-agent` and each action's.
 */
export function FirstStepsPage() {
  const page = useFirstStepsPage();

  useEffect(() => {
    logger.info("[FirstStepsPage] mounted");
  }, []);

  return <FirstStepsView {...page} />;
}

/** The page as its hook reports it: the steps, the count, and what each step opens. */
function FirstStepsView({ steps, progress, readOnly, open, hide }: UseFirstStepsPageResult) {
  const { t } = useTranslation();

  const action = (
    actionId: FirstStepAction,
    label: string,
    variant: "primary" | "tonal" | "outline" | "ghost",
    disabled = false,
  ) => (
    <Button
      id={`first-steps-action-${actionId}`}
      variant={variant}
      size="sm"
      disabled={disabled}
      onClick={() => open(actionId)}
    >
      {label}
    </Button>
  );
  const actions = (children: ReactNode) =>
    readOnly ? null : <div className="mt-2 flex flex-wrap items-center gap-2">{children}</div>;

  /** #1680 (the validated mock) — in the account's step until there is one, then in the holdings'. */
  const agent = (text: string) => (
    <div
      id="first-steps-agent"
      className="mt-2 flex w-full flex-wrap items-center gap-3 rounded-2xl bg-m3-secondary-container/50 p-3"
    >
      <Bot size={20} aria-hidden="true" className="shrink-0 text-m3-primary" />
      <p className="min-w-0 flex-1 text-sm text-m3-on-surface">{t(text)}</p>
      {action("agent", t("first_steps.agent_action"), "outline")}
    </div>
  );

  return (
    <div className="p-6">
      <section
        id="first-steps"
        aria-labelledby="first-steps-title"
        className="flex flex-col gap-2 rounded-3xl bg-m3-surface-container-low p-6"
      >
        <div className="flex flex-wrap items-center gap-3">
          <h1 id="first-steps-title" className="text-xl font-semibold text-m3-on-surface">
            {t("first_steps.title")}
          </h1>
          {progress && (
            <span
              id="first-steps-progress"
              className="rounded-full bg-m3-secondary-container px-2.5 py-0.5 text-xs text-m3-on-secondary-container"
            >
              {t("first_steps.progress", progress)}
            </span>
          )}
          <Button
            id="first-steps-hide"
            variant="ghost"
            size="sm"
            onClick={hide}
            className="ml-auto"
          >
            {t("first_steps.hide")}
          </Button>
        </div>
        <p className="text-sm text-m3-on-surface-variant">{t("first_steps.subtitle")}</p>
        {steps && (
          <ol className="mt-2 flex flex-col">
            <Step
              id="first-steps-account"
              number={1}
              icon={Wallet}
              title={t("first_steps.account_title")}
              text={t("first_steps.account_text")}
              done={steps.account}
              keepTextWhenDone
              actions={actions(
                <>
                  {action("create-account", t("first_steps.account_action"), "primary")}
                  {agent("first_steps.agent_text_no_account")}
                </>,
              )}
            />
            <Step
              id="first-steps-holdings"
              number={2}
              icon={FileUp}
              title={t("first_steps.holdings_title")}
              text={
                steps.account
                  ? t("first_steps.holdings_text")
                  : t("first_steps.holdings_text_waiting")
              }
              done={steps.holdings}
              actions={actions(
                <>
                  {action(
                    "opening-balance",
                    t("first_steps.holdings_opening"),
                    "tonal",
                    !steps.account,
                  )}
                  {action(
                    "available-cash",
                    t("first_steps.holdings_cash"),
                    "tonal",
                    !steps.account,
                  )}
                  {action("import", t("first_steps.holdings_import"), "ghost", !steps.account)}
                  {action("by-hand", t("first_steps.holdings_by_hand"), "ghost", !steps.account)}
                  {steps.account && agent("first_steps.agent_text")}
                </>,
              )}
            />
            <Step
              id="first-steps-prices"
              number={3}
              icon={LineChart}
              title={t("first_steps.prices_title")}
              text={t("first_steps.prices_text")}
              done={steps.prices}
              actions={actions(action("price-source", t("first_steps.prices_action"), "outline"))}
            />
            <Step
              id="first-steps-backup"
              number={4}
              icon={Save}
              title={t("first_steps.backup_title")}
              text={t("first_steps.backup_text")}
              done={steps.backup}
              actions={actions(action("backup", t("first_steps.backup_action"), "outline"))}
            />
          </ol>
        )}
      </section>
    </div>
  );
}
