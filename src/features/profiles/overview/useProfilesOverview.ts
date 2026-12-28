import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";
import type { ProfileOverview } from "@/bindings";
import { logger } from "@/lib/logger";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import type { I18nMessage } from "@/ui/format/i18n";
import { profileGateway } from "../gateway";
import type { ProfileChange } from "../profile_change/ProfileChangeDialog";
import { profileErrorToI18n } from "../shared/presenter";

/**
 * PFL-055 — every profile with its own figures, read on mount and again whenever a profile,
 * an account, a transaction, a price or a rate changes.
 */
export function useProfilesOverview() {
  const navigate = useNavigate();
  const [overview, setOverview] = useState<ProfileOverview | null>(null);
  const [error, setError] = useState<I18nMessage | null>(null);
  // AGT-100D — another profile waiting for the owner's word: it disconnects AI agents.
  const [change, setChange] = useState<ProfileChange | null>(null);

  const load = useCallback(async () => {
    const result = await profileGateway.getProfileOverview();
    if (result.status === "error") {
      logger.error("[useProfilesOverview] the overview could not be read", {
        code: result.error.code,
      });
      setError(profileErrorToI18n(result.error));
      return;
    }
    setError(null);
    setOverview(result.data);
  }, []);

  useEffect(() => {
    let isMounted = true;
    void load();
    const unlisten = profileGateway.subscribeToEvents((type) => {
      if (!isMounted) return;
      // MKT-181 — while a price fetch runs, its end is awaited, not each price.
      if (type === "AssetPriceUpdated" && useAppStore.getState().priceFetch.active) return;
      if (
        type === "ProfileUpdated" ||
        type === "AccountUpdated" ||
        type === "TransactionUpdated" ||
        type === "AssetPriceUpdated" ||
        type === "AssetPriceFetchCompleted" ||
        type === "CurrencyRateUpdated" ||
        type === "ReferenceCurrencyUpdated"
      ) {
        void load();
      }
    });
    return () => {
      isMounted = false;
      void unlisten.then((stop) => stop());
    };
  }, [load]);

  const openOnceChosen = async (profileId: string) => {
    setChange(null);
    const result = await profileGateway.setProfileInUse(profileId);
    if (result.status === "error") {
      logger.warn("[useProfilesOverview] the profile was not chosen", { code: result.error.code });
      setError(profileErrorToI18n(result.error));
      return;
    }
    void navigate({ to: "/accounts" });
  };

  // #768 (the validated mock) — a click makes the profile the one in use and opens its
  // accounts; asked first while an AI agent is connected (AGT-100D).
  const open = async (profileId: string) => {
    if (overview?.in_use === profileId) {
      void navigate({ to: "/accounts" });
      return;
    }
    const profile = (id?: string) => overview?.rows.find((row) => row.profile.id === id)?.profile;
    const from = profile(overview?.in_use);
    const to = profile(profileId);
    try {
      const agents = await profileGateway.connectedAgents();
      if (agents.length > 0 && from && to) {
        setChange({ from, to, agents });
        return;
      }
    } catch (e) {
      logger.error("[useProfilesOverview] the AI agents could not be read", { error: e });
      setError({ key: "error.Unknown" });
      return;
    }
    await openOnceChosen(profileId);
  };

  // DEM-023A — the profile in use is not chosen in the demo.
  const readOnly = useAppStore(selectDemoOpen);
  return {
    overview,
    error,
    open,
    readOnly,
    change,
    cancelChange: () => setChange(null),
    confirmChange: async () => {
      if (change) await openOnceChosen(change.to.id);
    },
  };
}
