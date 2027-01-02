import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect } from "react";
import type { FirstSteps } from "@/bindings";
import { openAccounts } from "@/lib/accountChoices";
import { firstStepsProgress } from "@/lib/firstSteps";
import { logger } from "@/lib/logger";
import { navigateWithModal } from "@/lib/modalSearch";
import { selectDemoOpen, useAppStore } from "@/lib/store";

/** The screens a step opens: each already does what the step asks (FST context). */
export type FirstStepAction =
  | "create-account"
  | "opening-balance"
  | "available-cash"
  | "import"
  | "agent"
  | "by-hand"
  | "price-source"
  | "backup";

export interface UseFirstStepsPageResult {
  /** The steps as the core reports them; null until read. */
  steps: FirstSteps | null;
  progress: { done: number; total: number } | null;
  /** DEM-020 — in the demo the steps show, with no action that would record. */
  readOnly: boolean;
  open: (action: FirstStepAction) => void;
  /** "Hide from the menu": the entry leaves the drawer; the accounts open. */
  hide: () => void;
}

/**
 * FST-010, #1030 (the validated mock) — the first steps' page: what the core reports, and for
 * each step the screen that already does it; a step creates nothing by itself.
 */
export function useFirstStepsPage(): UseFirstStepsPageResult {
  const navigate = useNavigate();
  const steps = useAppStore((state) => state.firstSteps);
  const accounts = useAppStore((state) => state.accounts);
  const readOnly = useAppStore(selectDemoOpen);
  const fetchFirstSteps = useAppStore((state) => state.fetchFirstSteps);
  const hideFirstSteps = useAppStore((state) => state.hideFirstSteps);

  // FST-020 — read again on each visit, as the portfolio stands.
  useEffect(() => {
    void fetchFirstSteps();
  }, [fetchFirstSteps]);

  // The holdings go into the profile in use's first account that is not archived (ACC-061).
  const accountId = openAccounts(accounts)[0]?.id;

  const open = useCallback(
    (action: FirstStepAction) => {
      logger.info("[FirstSteps] opening a step's screen", { action });
      switch (action) {
        case "create-account":
          navigateWithModal(navigate, "/accounts", { modal: "add-account" });
          return;
        case "opening-balance":
        case "available-cash":
          if (accountId) navigateWithModal(navigate, `/accounts/${accountId}`, { modal: action });
          return;
        case "import":
          if (accountId)
            navigateWithModal(navigate, `/accounts/${accountId}`, { modal: "account-import" });
          return;
        case "by-hand":
          if (accountId)
            navigateWithModal(navigate, "/first-steps", {
              modal: "add-transaction",
              prefillAccountId: accountId,
            });
          return;
        case "agent":
          navigateWithModal(navigate, "/first-steps", {
            modal: "settings",
            settingsSection: "agents",
          });
          return;
        case "price-source":
          navigateWithModal(navigate, "/first-steps", {
            modal: "settings",
            settingsSection: "prices",
          });
          return;
        case "backup":
          navigateWithModal(navigate, "/first-steps", {
            modal: "settings",
            settingsSection: "your_data",
          });
          return;
      }
    },
    [navigate, accountId],
  );

  const hide = useCallback(() => {
    hideFirstSteps();
    navigate({ to: "/accounts" });
  }, [hideFirstSteps, navigate]);

  return {
    steps,
    progress: steps ? firstStepsProgress(steps) : null,
    readOnly,
    open,
    hide,
  };
}
