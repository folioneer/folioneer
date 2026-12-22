import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { getAgentProgramPath } from "../gateway";
import { type AgentClient, connectionSnippet, programPathErrorKey } from "./presenter";

interface UseConnectAgentResult {
  /** The AI agent client whose steps are shown. */
  client: AgentClient;
  setClient: (client: AgentClient) => void;
  /** What to copy for `client`; null until the program's path is read, or when it cannot be. */
  snippet: string | null;
  /** The text key of why the path cannot be told, null while it can. */
  errorKey: string | null;
  copy: () => Promise<void>;
}

/** #865 — how to connect an AI agent client: the running program's path, in the client's form. */
export function useConnectAgent(): UseConnectAgentResult {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const [client, setClient] = useState<AgentClient>("claude_code");
  const [program, setProgram] = useState<string | null>(null);
  const [errorKey, setErrorKey] = useState<string | null>(null);

  useEffect(() => {
    logger.info("[useConnectAgent] mounted");
    let active = true;
    const read = async () => {
      try {
        const result = await getAgentProgramPath();
        if (!active) return;
        if (result.status === "ok") setProgram(result.data);
        else setErrorKey(programPathErrorKey(result.error));
      } catch (e) {
        logger.error("[useConnectAgent] program path not read", { error: e });
        if (active) setErrorKey("error.Unknown");
      }
    };
    void read();
    return () => {
      active = false;
    };
  }, []);

  const snippet = program === null ? null : connectionSnippet(client, program);

  const copy = useCallback(async () => {
    if (snippet === null) return;
    try {
      await navigator.clipboard.writeText(snippet);
      showSnackbar(t("settings.connect_agent.copied"), "success");
    } catch (e) {
      logger.error("[useConnectAgent] copying failed", { error: e });
      showSnackbar(t("settings.connect_agent.copy_failed"), "error");
    }
  }, [showSnackbar, snippet, t]);

  return { client, setClient, snippet, errorKey, copy };
}
