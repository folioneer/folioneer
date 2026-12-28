import { Copy } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components/button/Button";
import { TabList } from "@/ui/components/navigation/TabList";
import { AGENT_CLIENTS } from "./presenter";
import { useConnectAgent } from "./useConnectAgent";

/** #865 (the validated mock) — how to connect each AI agent client, ready to copy. */
export function ConnectAgent() {
  const { t } = useTranslation();
  const { client, setClient, snippet, file, errorKey, copy } = useConnectAgent();

  if (errorKey !== null) {
    return (
      <p id="settings-connect-agent-error" role="alert" className="text-sm text-m3-error">
        {t(errorKey)}
      </p>
    );
  }
  if (snippet === null) {
    return (
      <p id="settings-connect-agent-loading" className="text-sm text-m3-on-surface-variant">
        {t("settings.connect_agent.loading")}
      </p>
    );
  }

  return (
    <div id="settings-connect-agent" className="flex flex-col gap-3">
      <h3 className="text-sm font-medium text-m3-on-surface">
        {t("settings.connect_agent.title")}
      </h3>
      <TabList
        id="settings-connect-agent-client"
        label={t("settings.connect_agent.title")}
        tabs={AGENT_CLIENTS.map((value) => ({
          value,
          label: t(`settings.connect_agent.client_${value}`),
        }))}
        selected={client}
        onSelect={setClient}
      />
      <div
        id="settings-connect-agent-client-panel"
        role="tabpanel"
        aria-labelledby={`settings-connect-agent-client-${client}`}
        className="flex flex-col gap-3"
      >
        {file !== null && (
          <p
            id="settings-connect-agent-file"
            className="select-text break-words text-sm text-m3-on-surface"
          >
            {t("settings.connect_agent.file_claude_desktop", { address: file })}
          </p>
        )}
        <p className="text-sm text-m3-on-surface-variant">
          {t(`settings.connect_agent.steps_${client}`)}
        </p>
        <div className="flex flex-col gap-2 rounded-xl bg-m3-surface-variant/30 p-3">
          <pre
            id="settings-connect-agent-snippet"
            className="whitespace-pre-wrap break-words font-mono text-xs text-m3-on-surface"
          >
            {snippet}
          </pre>
          <Button
            id="settings-connect-agent-copy"
            variant="outline"
            size="sm"
            icon={<Copy size={14} />}
            className="self-end"
            onClick={() => void copy()}
          >
            {t("settings.connect_agent.copy")}
          </Button>
        </div>
      </div>
      <p className="text-xs text-m3-on-surface-variant">{t("settings.connect_agent.next")}</p>
    </div>
  );
}
