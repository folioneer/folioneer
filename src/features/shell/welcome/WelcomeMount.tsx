import { useNavigate, useSearch } from "@tanstack/react-router";
import { useCallback, useState } from "react";
import { patchModalSearch } from "@/lib/modalSearch";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import { markWelcomeAnswered, welcomeAnswered } from "@/lib/welcomeStorage";
import { Welcome } from "./Welcome";

/**
 * #505 — Shell-level mount of the welcome. Two entry paths:
 *
 * - Launch: a portfolio with no account, the welcome never answered on this computer.
 * - On demand: `?modal=welcome`, Settings › General's "Open the welcome" (F31).
 *
 * Never over the demo: exploring it closes the welcome unanswered, so it opens again once the
 * demo is left on a portfolio still empty.
 */
export function WelcomeMount() {
  const navigate = useNavigate();
  const search = useSearch({ strict: false }) as Record<string, unknown>;
  const onDemand = search.modal === "welcome";
  const accountsRead = useAppStore((state) => state.accountsRead);
  const noAccount = useAppStore((state) => state.accounts.length === 0);
  const demoOpen = useAppStore(selectDemoOpen);
  const [answered, setAnswered] = useState(welcomeAnswered);

  const close = useCallback(() => {
    if (onDemand) patchModalSearch(navigate, { modal: undefined }, { replace: true });
  }, [onDemand, navigate]);

  const onAnswered = useCallback(() => {
    markWelcomeAnswered();
    setAnswered(true);
    close();
  }, [close]);

  const atLaunch = accountsRead && noAccount && !answered;
  if (demoOpen || !(onDemand || atLaunch)) return null;
  return <Welcome onAnswered={onAnswered} onDemo={close} />;
}
