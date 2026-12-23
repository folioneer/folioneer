import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { Profile } from "@/bindings";
import { logger } from "@/lib/logger";
import { ConfirmationDialog } from "@/ui/components/modal/Dialog";
import { agentNames, profileDisplayName } from "../shared/presenter";

/** A change of profile waiting for the owner's word, and the AI agents it disconnects. */
export interface ProfileChange {
  from: Profile;
  to: Profile;
  agents: string[];
}

interface ProfileChangeDialogProps {
  change: ProfileChange | null;
  onCancel: () => void;
  onConfirm: () => Promise<void>;
}

/**
 * AGT-100D (#1308, the validated mock) — says which AI agents another profile disconnects,
 * before it is chosen. Shown only while one is connected.
 */
export function ProfileChangeDialog({ change, onCancel, onConfirm }: ProfileChangeDialogProps) {
  const { t, i18n } = useTranslation();
  const isOpen = change !== null;

  useEffect(() => {
    if (isOpen) logger.info("[ProfileChangeDialog] mounted");
  }, [isOpen]);

  if (!change) return null;

  const defaultName = t("profile.default_name");
  return (
    <ConfirmationDialog
      isOpen
      onCancel={onCancel}
      onConfirm={onConfirm}
      title={t("profile.change.title", { name: profileDisplayName(change.to, defaultName) })}
      message={t("profile.change.message", {
        count: change.agents.length,
        clients: agentNames(change.agents, i18n.language),
        current: profileDisplayName(change.from, defaultName),
      })}
      confirmLabel={t("profile.change.confirm")}
      cancelLabel={t("action.cancel")}
      confirmId="profile-switch-confirm"
    />
  );
}
