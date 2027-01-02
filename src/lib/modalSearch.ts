import {
  type useNavigate,
  useNavigate as useRouterNavigate,
  useSearch,
} from "@tanstack/react-router";
import { useEffect, useRef } from "react";

type NavigateFn = ReturnType<typeof useNavigate>;

/**
 * Shell-level URL params that drive modal mounting (consumed by
 * AssetEditModalMount). They are absent from every route's `validateSearch`
 * so they don't cascade typing onto the rootRoute and every child route.
 */
export type ModalSearchParams = {
  modal?: string;
  editAssetId?: string;
  focusField?: string;
  /** An asset's prices, from the list of assets (MKT-070, `modal=asset-prices`). */
  pricesAssetId?: string;
  /** Cash-transaction edit (CSH-111): the transaction id + the (account, asset) needed to refetch it. */
  editTxId?: string;
  editTxAccountId?: string;
  editTxAssetId?: string;
  /** Transfer edit (TRF-057): the transfer corrected as one (`modal=edit-transfer`). */
  editTransferId?: string;
  /** Share exchange edit (SHX-030): the exchange corrected as one (`modal=edit-share-exchange`). */
  editShareExchangeId?: string;
  /** Record-FX-rate shortcut (FXR-012): the directed pair to pre-fill (`modal=record-fx-rate`). */
  fxFrom?: string;
  fxTo?: string;
  /** Add-transaction modal (ACD-035/036): account to pre-fill (`modal=add-transaction`). */
  prefillAccountId?: string;
  /** Settings opened on one of its sections (`modal=settings`, #1030). */
  settingsSection?: string;
};

/**
 * Merge `patch` into the current URL search params via `navigate`. This is the
 * single boundary that casts past per-route `validateSearch` typing for the
 * untyped shell-level modal params; call sites stay fully typed.
 */
export function patchModalSearch(
  navigate: NavigateFn,
  patch: ModalSearchParams,
  options?: { replace?: boolean },
): void {
  navigate({
    // biome-ignore lint/suspicious/noExplicitAny: shell-level modal params bypass per-route validateSearch typing
    search: ((prev: Record<string, unknown>) => ({ ...prev, ...patch })) as any,
    replace: options?.replace,
  });
}

/**
 * #1030 — goes to `to` with shell-level modal params: a page of another feature opened on one of
 * its dialogs (F23 — routing is the entry to another feature's surface).
 */
export function navigateWithModal(
  navigate: NavigateFn,
  to: string,
  params: ModalSearchParams,
): void {
  // biome-ignore lint/suspicious/noExplicitAny: a path built at run time and the shell-level modal params bypass the typed routes
  navigate({ to, search: params } as any);
}

/**
 * #1030 — a page opens its own dialog once when it is reached with `?modal=<modal>`; the param
 * is cleared at once, so going back does not open it again.
 */
export function useOpenOnModalParam(modal: string, open: () => void): void {
  const search = useSearch({ strict: false }) as Record<string, unknown>;
  const navigate = useRouterNavigate();
  const asked = search.modal === modal;
  const openRef = useRef(open);
  openRef.current = open;
  useEffect(() => {
    if (!asked) return;
    openRef.current();
    patchModalSearch(navigate, { modal: undefined }, { replace: true });
  }, [asked, navigate]);
}
