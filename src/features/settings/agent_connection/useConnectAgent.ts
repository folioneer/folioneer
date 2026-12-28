import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AgentProgram } from "@/bindings";
import { logger } from "@/lib/logger";
import { useSnackbar } from "@/ui/components/snackbar/snackbarStore";
import { getAgentProgram } from "../gateway";
import { type AgentClient, connectionSnippet, programPathErrorKey } from "./presenter";

interface UseConnectAgentResult {
  /** The AI agent client whose steps are shown. */
  client: AgentClient;
  setClient: (client: AgentClient) => void;
  /** What to copy for `client`; null until the program's path is read, or when it cannot be. */
  snippet: string | null;
  /** #1555 — the address of the file that connects `client` with nothing to type, if any. */
  file: string | null;
  /** The text key of why the path cannot be told, null while it can. */
  errorKey: string | null;
  copy: () => Promise<void>;
}

/** #865 — how to connect an AI agent client: the running program's path, in the client's form. */
export function useConnectAgent(): UseConnectAgentResult {
  const { t } = useTranslation();
  const showSnackbar = useSnackbar();
  const [client, setClient] = useState<AgentClient>("claude_code");
  const [program, setProgram] = useState<AgentProgram | null>(null);
  const [errorKey, setErrorKey] = useState<string | null>(null);

  useEffect(() => {
    logger.info("[useConnectAgent] mounted");
    let active = true;
    const read = async () => {
      try {
        const result = await getAgentProgram();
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

  const snippet = program === null ? null : connectionSnippet(client, program.path);
  const file = client === "claude_desktop" ? (program?.claude_desktop_file ?? null) : null;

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

  return { client, setClient, snippet, file, errorKey, copy };
}
