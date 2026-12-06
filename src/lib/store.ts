import { getName, getVersion } from "@tauri-apps/api/app";
import i18next from "i18next";
import { create } from "zustand";
import {
  type Account,
  type Asset,
  type AssetCategory,
  events,
  type FirstSteps,
  type UnpricedAsset,
} from "../bindings";
import { accountGateway } from "../features/accounts/gateway";
import { assetGateway } from "../features/assets/gateway";
import { categoryGateway } from "../features/categories/gateway";
import {
  getCapabilities,
  getDemoState,
  getFirstSteps,
  getReferenceCurrency,
} from "../features/shell/gateway";
import { type SnackbarVariant, useSnackbarStore } from "../ui/components/snackbar/snackbarStore";
import {
  clearFirstStepsLeft,
  firstStepsKept,
  firstStepsLeftTheMenu,
  markFirstStepsFinished,
  markFirstStepsHidden,
} from "./firstStepsStorage";
import { logger } from "./logger";

/**
 * Builds the snackbar for a finished price-fetch task (MKT-145), or `null` when
 * the task fully succeeded (`skipped === 0`) and nothing should be shown.
 */
export function buildPriceFetchFeedback(
  ok: number,
  skipped: number,
): { message: string; variant: SnackbarVariant } | null {
  if (skipped === 0) return null;
  return ok > 0
    ? { message: i18next.t("mkt.fetch_completed_partial", { ok, skipped }), variant: "info" }
    : { message: i18next.t("mkt.fetch_completed_failed", { skipped }), variant: "error" };
}

interface AppState {
  // Application metadata
  appName: string;
  appVersion: string;

  // Data
  assets: Asset[];
  categories: AssetCategory[];
  accounts: Account[];

  // Assets a fetch task could not price (MKT-170); drives the manual-fill modal.
  unpricedAssets: UnpricedAsset[];

  // MKT-180 — in-flight price-fetch progress; drives the shell progress bar and
  // the MKT-181 re-fetch coalescing in the view hooks.
  priceFetch: { active: boolean; done: number; total: number };
  // MKT-211 — whether this build has an External provider; read before the router mounts.
  hasExternalProvider: boolean;
  // UPD-030/031 — the distribution channel this build belongs to; null for the public build.
  distributionChannel: string | null;
  // GPF-011 / FXR-128 — the portfolio's reference currency; new-account and new-asset forms
  // preselect it. EUR until it is read (FXR-122).
  referenceCurrency: string;
  // DEM-018 — whether a demo exists for the portfolio's country, and whether it is open: while
  // it is, every screen reads as the as-of view does, with no action that would record.
  demo: { available: boolean; open: boolean };
  // FST-010 — which first steps are done, always the user's portfolio's (FST-021); null until read.
  firstSteps: FirstSteps | null;
  // #1030 — whether "First steps" is in the drawer: neither hidden nor finished on this computer.
  firstStepsInMenu: boolean;

  // Loading states
  isLoadingAssets: boolean;
  isLoadingCategories: boolean;
  isLoadingAccounts: boolean;
  isInitialized: boolean;

  // Error handling
  assetsError: string | null;
  /** F29 — the asset list was read once: a later re-read keeps it on screen. */
  assetsRead: boolean;
  // Whether the accounts were read once: until then, none listed means nothing yet (#505).
  accountsRead: boolean;
  categoriesError: string | null;
  accountsError: string | null;

  // Actions
  fetchAssets: () => Promise<void>;
  fetchCategories: () => Promise<void>;
  fetchAccounts: () => Promise<void>;
  fetchReferenceCurrency: () => Promise<void>;
  /** DEM-018 — asks again what the interface is told about the demo. */
  fetchDemoState: () => Promise<void>;
  /** FST-020 — reads the first steps again, as the portfolio stands. */
  fetchFirstSteps: () => Promise<void>;
  /** #1030 — "Hide from the menu": the entry leaves the drawer on this computer. */
  hideFirstSteps: () => void;
  /** #1030 — Settings › General: the entry is back in the drawer. */
  showFirstSteps: () => void;
  /** MKT-211 — asks again what the interface was told, when the choice changes. */
  refreshExternalProvider: () => Promise<void>;

  // MKT-177 — dismiss the manual-fill modal, clearing the unpriced list.
  clearUnpricedAssets: () => void;

  // Initialization
  isAnyLoading: () => boolean;
  init: () => () => void;
}

/**
 * MKT-172 / PMV-018 — whether the manual-fill modal holds the screen. The one
 * definition its shell mount and every other reader consume.
 */
export const selectUnpricedModalOpen = (state: AppState): boolean =>
  state.unpricedAssets.length > 0;

/**
 * MKT-212 — whether the interface may offer what needs an External provider: a fetch
 * task, a price history backfill, the price refresh lock, the scheduled fetch.
 */
export const selectHasExternalProvider = (state: AppState): boolean => state.hasExternalProvider;

/** DEM-020 — whether the demo is open: the screens offer no action that would record. */
export const selectDemoOpen = (state: AppState): boolean => state.demo.open;

/**
 * FST-010, FST-014 — how many of the steps reported are done: the backup step counts only once
 * the core reports it.
 */
export function firstStepsProgress(steps: FirstSteps): { done: number; total: number } {
  const states = [steps.account, steps.holdings, steps.prices];
  if (steps.backup !== null) states.push(steps.backup);
  return { done: states.filter(Boolean).length, total: states.length };
}

/** TRF-050 / TRF-051 — the portfolio's accounts a holding of `accountId` can be transferred to. */
export const otherAccounts = (accounts: Account[], accountId: string): Account[] =>
  accounts.filter((a) => a.id !== accountId);

export const useAppStore = create<AppState>((set, get) => {
  return {
    appName: "Folioneer",
    appVersion: "...",
    assets: [],
    categories: [],
    accounts: [],
    unpricedAssets: [],
    priceFetch: { active: false, done: 0, total: 0 },
    // MKT-214 — none is the default; `init` reads the real answer before `isInitialized`
    // flips, and a failed read offers nothing that could not run (MKT-212).
    hasExternalProvider: false,
    distributionChannel: null,
    referenceCurrency: "EUR",
    // DEM-015 — a launch starts on the user's portfolio.
    demo: { available: false, open: false },
    firstSteps: null,
    firstStepsInMenu: !firstStepsLeftTheMenu(),
    isLoadingAssets: false,
    isLoadingCategories: false,
    isLoadingAccounts: false,
    isInitialized: false,
    assetsError: null,
    assetsRead: false,
    categoriesError: null,
    accountsError: null,
    accountsRead: false,

    fetchAssets: async () => {
      // F29 — the loading state shows for the first read and for a Retry after a failed
      // read; a re-read after a change keeps the listed assets on screen.
      const { assetsRead, assetsError } = get();
      set({ isLoadingAssets: !assetsRead || assetsError !== null, assetsError: null });
      const result = await assetGateway.getAssetsWithArchived();
      if (result.status === "ok") {
        set({ assets: result.data, isLoadingAssets: false, assetsRead: true });
      } else {
        set({
          assetsError: `error.${result.error.code}`,
          isLoadingAssets: false,
        });
      }
    },

    fetchCategories: async () => {
      set({ isLoadingCategories: true, categoriesError: null });
      const result = await categoryGateway.getCategories();
      if (result.status === "ok") {
        set({ categories: result.data, isLoadingCategories: false });
      } else {
        set({
          categoriesError: `error.${result.error.code}`,
          isLoadingCategories: false,
        });
      }
    },

    fetchAccounts: async () => {
      set({ isLoadingAccounts: true, accountsError: null });
      const result = await accountGateway.getAccounts();
      if (result.status === "ok") {
        set({ accounts: result.data, isLoadingAccounts: false, accountsRead: true });
      } else {
        set({
          accountsError: `error.${result.error.code}`,
          isLoadingAccounts: false,
        });
      }
    },

    refreshExternalProvider: async () => {
      try {
        const capabilities = await getCapabilities();
        set({ hasExternalProvider: capabilities.external_provider });
      } catch (e) {
        // MKT-212 — what cannot be read offers nothing that could not run.
        logger.error("[store] failed to read the build's capabilities", e);
        set({ hasExternalProvider: false });
      }
      // FST-013-E1 — a price source chosen gets the prices step done.
      await get().fetchFirstSteps();
    },

    // FXR-128 — a failed read keeps the last known currency and is logged.
    fetchReferenceCurrency: async () => {
      const result = await getReferenceCurrency();
      if (result.status === "ok") {
        set({ referenceCurrency: result.data.currency });
      } else {
        logger.error("[store] failed to read the reference currency", result.error);
      }
    },

    // DEM-018 — a failed read offers no demo and keeps the user's portfolio shown.
    fetchDemoState: async () => {
      try {
        const state = await getDemoState();
        set({ demo: { available: state.available, open: state.open } });
      } catch (e) {
        logger.error("[store] failed to read the demo's state", e);
      }
    },

    // FST-022 — the core answers every step; a failed call keeps the last steps and is logged.
    fetchFirstSteps: async () => {
      try {
        const steps = await getFirstSteps();
        set({ firstSteps: steps });
        // #1030 — once every step is done, the entry leaves the drawer for good; brought back
        // from Settings, it stays until hidden.
        const { done, total } = firstStepsProgress(steps);
        if (done === total && get().firstStepsInMenu && !firstStepsKept()) {
          markFirstStepsFinished();
          set({ firstStepsInMenu: false });
        }
      } catch (e) {
        logger.error("[store] failed to read the first steps", e);
      }
    },

    hideFirstSteps: () => {
      markFirstStepsHidden();
      set({ firstStepsInMenu: false });
    },

    showFirstSteps: () => {
      clearFirstStepsLeft();
      set({ firstStepsInMenu: true });
    },

    clearUnpricedAssets: () => set({ unpricedAssets: [] }),

    isAnyLoading: () => {
      const state = get();
      return state.isLoadingAssets || state.isLoadingCategories || state.isLoadingAccounts;
    },

    init: () => {
      if (get().isInitialized) {
        return () => {};
      }

      const {
        fetchAssets,
        fetchCategories,
        fetchAccounts,
        fetchReferenceCurrency,
        fetchDemoState,
        fetchFirstSteps,
      } = get();

      const fetchMetadata = async () => {
        try {
          const [name, version] = await Promise.all([getName(), getVersion()]);
          set({ appName: name, appVersion: version });
        } catch (e) {
          logger.error("[store] failed to fetch app metadata", e);
        }
      };

      // MKT-211, UPD-030 — a failure keeps the defaults and is logged; the channel is settled
      // for the run, the provider follows the choice (`refreshExternalProvider`).
      const fetchCapabilities = async () => {
        try {
          const capabilities = await getCapabilities();
          set({
            hasExternalProvider: capabilities.external_provider,
            distributionChannel: capabilities.distribution_channel,
          });
        } catch (e) {
          logger.error("[store] failed to read the build's capabilities", e);
        }
      };

      // initial parallelized fetch
      Promise.all([
        fetchAssets(),
        fetchCategories(),
        fetchAccounts(),
        fetchMetadata(),
        fetchCapabilities(),
        fetchReferenceCurrency(),
        fetchDemoState(),
        fetchFirstSteps(),
      ]).then(() => {
        set({ isInitialized: true });
      });

      const reReadThePortfolio = () => {
        fetchDemoState();
        fetchAssets();
        fetchCategories();
        fetchAccounts();
        fetchReferenceCurrency();
      };

      // Bus Event
      const eventMap: Record<string, () => void> = {
        AssetUpdated: fetchAssets,
        CategoryUpdated: fetchCategories,
        // FST-011, FST-020 — an account created or removed changes the account step.
        AccountUpdated: () => {
          fetchAccounts();
          fetchFirstSteps();
        },
        // FST-012, FST-013 — a transaction brings holdings in, and may record a price.
        TransactionUpdated: fetchFirstSteps,
        // FST-013 — a price recorded, by hand or by an agent; a fetch re-reads once, at its end
        // (MKT-181).
        AssetPriceUpdated: () => {
          if (!get().priceFetch.active) fetchFirstSteps();
        },
        ReferenceCurrencyUpdated: fetchReferenceCurrency,
        // PFL-051, FST-011-E3 — another profile in use: its accounts and its steps.
        ProfileUpdated: () => {
          fetchAccounts();
          fetchFirstSteps();
        },
        // SYN-064 — a bare marker: a run applied other devices' changes, so every
        // cached slice is re-read.
        SyncCompleted: () => {
          fetchAssets();
          fetchCategories();
          fetchAccounts();
          fetchReferenceCurrency();
          fetchDemoState();
          fetchFirstSteps();
        },
        // DEM-011, ACC-041B — whether a demo is offered follows the portfolio's country.
        PortfolioCountryUpdated: fetchDemoState,
        // DEM-016 — the portfolio read changed: every cached slice is re-read from it.
        DemoOpened: reReadThePortfolio,
        DemoLeft: reReadThePortfolio,
      };

      // Events handled locally by feature hooks (e.g. useAccountDetails) — not global store concerns
      const locallyHandledEvents = new Set([
        "CurrencyRateUpdated",
        "CurrencyPairUpdated",
        "HoldingNoteUpdated",
        "AgentConnectionChanged",
      ]);

      // Setup event listeners
      const unlistenPromise = events.event.listen((event) => {
        const payload = event.payload;
        // The global store is the app's single always-on event sink, so a
        // launch-time fetch-failure snackbar surfaces regardless of the open view.
        // MKT-180 — track in-flight fetch progress for the shell progress bar.
        if (payload.type === "AssetPriceFetchProgress") {
          set({ priceFetch: { active: true, done: payload.done, total: payload.total } });
          return;
        }
        if (payload.type === "AssetPriceFetchCompleted") {
          // MKT-180 — the task is over; hide the progress bar.
          set({ priceFetch: { active: false, done: 0, total: 0 } });
          // FST-013 — a fetch records prices.
          get().fetchFirstSteps();
          // MKT-172/173 — each completed fetch refreshes the unpriced list. A
          // non-empty list opens the manual-fill modal and supersedes the MKT-145
          // snackbar; an empty list clears any stale modal and lets the snackbar
          // surface the outcome as before.
          set({ unpricedAssets: payload.unpriced });
          if (payload.unpriced.length === 0) {
            const feedback = buildPriceFetchFeedback(payload.ok, payload.skipped);
            if (feedback) {
              useSnackbarStore.getState().show(feedback.message, feedback.variant);
            }
          }
          return;
        }
        const handler = eventMap[payload.type];
        if (handler) {
          handler();
        } else if (!locallyHandledEvents.has(payload.type)) {
          logger.debug("[store] unhandled event", { type: payload.type });
        }
      });

      // Return cleanup function
      return () => {
        unlistenPromise.then((unlisten) => unlisten());
        set({ isInitialized: false });
      };
    },
  };
});
