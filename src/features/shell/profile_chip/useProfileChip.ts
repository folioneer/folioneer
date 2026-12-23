import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";
import type { ProfileList } from "@/bindings";
import type { ProfileChange } from "@/features/profiles";
import { logger } from "@/lib/logger";
import type { I18nMessage } from "@/ui/format/i18n";
import {
  getAgentConnectionState,
  listProfiles,
  onProfilesChanged,
  setProfileInUse,
} from "../gateway";
import { profileErrorToI18n } from "../shared/presenter";

/** Which dialog the chip opened, if any. */
type ProfileDialog = "add" | "manage" | null;

/**
 * PFL-012 / PFL-023 / PFL-032 — the header's profile chip: the profiles and the one in use,
 * read on mount and again on `ProfileUpdated` and `AccountUpdated` (the counts).
 */
export function useProfileChip() {
  const navigate = useNavigate();
  const [list, setList] = useState<ProfileList | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [dialog, setDialog] = useState<ProfileDialog>(null);
  const [error, setError] = useState<I18nMessage | null>(null);
  // AGT-100D — another profile waiting for the owner's word: it disconnects AI agents.
  const [change, setChange] = useState<ProfileChange | null>(null);

  const load = useCallback(async () => {
    const result = await listProfiles();
    if (result.status === "error") {
      logger.error("[useProfileChip] the profiles could not be read", { code: result.error.code });
      setError(profileErrorToI18n(result.error));
      return;
    }
    setList(result.data);
  }, []);

  useEffect(() => {
    let isMounted = true;
    void load();
    const unlisten = onProfilesChanged(() => {
      if (isMounted) void load();
    });
    return () => {
      isMounted = false;
      void unlisten.then((stop) => stop());
    };
  }, [load]);

  // PFL-032 / PFL-032A — another profile becomes the one in use; the window returns to the
  // account list, which the new profile's accounts fill.
  const switchTo = async (profileId: string) => {
    setChange(null);
    const result = await setProfileInUse(profileId);
    if (result.status === "error") {
      logger.warn("[useProfileChip] the profile was not chosen", { code: result.error.code });
      setError(profileErrorToI18n(result.error));
      return;
    }
    void navigate({ to: "/accounts" });
  };

  const profileOf = (id?: string) =>
    list?.profiles.find((summary) => summary.profile.id === id)?.profile ?? null;
  const inUse = profileOf(list?.in_use);

  // AGT-100D — asked first while an AI agent is connected.
  const choose = async (profileId: string) => {
    setMenuOpen(false);
    if (list?.in_use === profileId) return;
    const to = profileOf(profileId);
    try {
      const { sessions } = await getAgentConnectionState();
      if (sessions.length > 0 && inUse && to) {
        setChange({ from: inUse, to, agents: sessions.map((session) => session.client) });
        return;
      }
    } catch (e) {
      logger.error("[useProfileChip] the AI agents could not be read", { error: e });
      setError({ key: "error.Unknown" });
      return;
    }
    await switchTo(profileId);
  };

  const openDialog = (next: Exclude<ProfileDialog, null>) => {
    setMenuOpen(false);
    setDialog(next);
  };

  return {
    profiles: list?.profiles ?? [],
    inUse,
    menuOpen,
    toggleMenu: () => setMenuOpen((open) => !open),
    closeMenu: () => setMenuOpen(false),
    choose,
    change,
    cancelChange: () => setChange(null),
    confirmChange: async () => {
      if (change) await switchTo(change.to.id);
    },
    dialog,
    openDialog,
    closeDialog: () => setDialog(null),
    error,
    clearError: () => setError(null),
  };
}
