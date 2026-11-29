import { useNavigate, useSearch } from "@tanstack/react-router";
import { useCallback } from "react";
import { ShareExchangeEditModal } from "@/features/account_details/share_exchange_transaction/ShareExchangeEditModal";
import { patchModalSearch } from "@/lib/modalSearch";

/**
 * Shell-level URL-driven mount for correcting a share exchange (SHX-030).
 *
 * Subscribes to URL search params (`modal=edit-share-exchange&editShareExchangeId=…`) and overlays the
 * exchange's form for the whole exchange. The journals (a sibling feature) open it from any
 * part of the exchange by mutating URL params only — no cross-feature import at the call
 * site (B13).
 */
export function ShareExchangeEditModalMount() {
  const search = useSearch({ strict: false }) as Record<string, unknown>;
  const navigate = useNavigate();

  const modal = typeof search.modal === "string" ? search.modal : undefined;
  const shareExchangeId =
    typeof search.editShareExchangeId === "string" ? search.editShareExchangeId : undefined;

  const handleClose = useCallback(() => {
    patchModalSearch(
      navigate,
      { modal: undefined, editShareExchangeId: undefined },
      { replace: true },
    );
  }, [navigate]);

  if (modal !== "edit-share-exchange" || !shareExchangeId) return null;

  return (
    <ShareExchangeEditModal
      key={shareExchangeId}
      shareExchangeId={shareExchangeId}
      onClose={handleClose}
      onSubmitSuccess={handleClose}
    />
  );
}
