import { create } from "zustand";
import type { AssetLookupResult } from "@/bindings";

/**
 * What the asset starts from: `prefill`, the form filled in (IMP-052); `keyword`, the lookup
 * with what the user typed, not searched yet (WEB-010A).
 */
export type AssetCreationRequest = { onCreated: (assetId: string) => void } & (
  | { prefill: AssetLookupResult }
  | { keyword: string }
);

interface AssetCreationState {
  request: AssetCreationRequest | null;
  open: (request: AssetCreationRequest) => void;
  close: () => void;
}

/**
 * Another feature's request for a new asset, and for the id of the asset created. It opens
 * over the form that asks, which keeps its values (WEB-010B). The shell hosts the form (`AssetCreationMount`, F26): a request holds a
 * callback, which a modal URL parameter could not.
 */
export const useAssetCreationRequest = create<AssetCreationState>((set) => ({
  request: null,
  open: (request) => set({ request }),
  close: () => set({ request: null }),
}));
