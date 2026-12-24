import {
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  redirect,
} from "@tanstack/react-router";
import { AccountDetailsView } from "@/features/account_details";
import { AccountManager } from "@/features/accounts";
import { AssetManager } from "@/features/assets";
import { CategoryManager } from "@/features/categories";
import { CurrencyRatesView } from "@/features/currency";
import { DesignSystemPage } from "@/features/design-system";
import { FirstStepsPage } from "@/features/first_steps";
import { AccountPerformancePage, GlobalPerformancePage } from "@/features/performance";
import { ProfilesOverview } from "@/features/profiles";
import {
  AccountJournalPage,
  AddTransactionPage,
  TransactionListPage,
} from "@/features/transactions";
import { getLastPath } from "@/lib/lastPath";
import { AppShell } from "./AppShell";

const rootRoute = createRootRoute({ component: AppShell });

const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  beforeLoad: () => {
    const path = getLastPath();
    if (path === "/assets") {
      throw redirect({
        to: "/assets",
        search: { createNew: undefined, returnPath: undefined },
      });
    }
    throw redirect({ to: path });
  },
});

const assetsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/assets",
  component: AssetManager,
  validateSearch: (search: Record<string, unknown>) => ({
    createNew: typeof search.createNew === "string" ? search.createNew : undefined,
    returnPath: typeof search.returnPath === "string" ? search.returnPath : undefined,
  }),
});

const accountsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/accounts",
  component: AccountManager,
});

const accountDetailsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/accounts/$accountId",
  component: AccountDetailsView,
  // MKT-209 — the asset of the holding the page opens on.
  validateSearch: (search: Record<string, unknown>): { holding?: string } => ({
    holding: typeof search.holding === "string" ? search.holding : undefined,
  }),
});

const accountPerformanceRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/accounts/$accountId/performance",
  component: AccountPerformancePage,
});

const globalPerformanceRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/performance",
  component: GlobalPerformancePage,
});

const accountJournalRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/accounts/$accountId/journal",
  component: AccountJournalPage,
});

const transactionListRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/accounts/$accountId/transactions/$assetId",
  component: TransactionListPage,
  validateSearch: (
    search: Record<string, unknown>,
  ): { pendingTransactionAssetId?: string; selectedAccountId?: string } => ({
    pendingTransactionAssetId:
      typeof search.pendingTransactionAssetId === "string"
        ? search.pendingTransactionAssetId
        : undefined,
    // TXL-015 — the account the filter selected, when it differs from the route's: Back goes there.
    selectedAccountId:
      typeof search.selectedAccountId === "string" ? search.selectedAccountId : undefined,
  }),
});

const addTransactionRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/transactions/new",
  component: AddTransactionPage,
  validateSearch: (search: Record<string, unknown>) => ({
    prefillAssetId: typeof search.prefillAssetId === "string" ? search.prefillAssetId : undefined,
    prefillAccountId:
      typeof search.prefillAccountId === "string" ? search.prefillAccountId : undefined,
  }),
});

const categoriesRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/categories",
  component: CategoryManager,
});

// PFL-055 (#768) — every profile with its own figures.
const profilesRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/profiles",
  component: ProfilesOverview,
});

const currencyRatesRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/currency-rates",
  component: CurrencyRatesView,
});

// #1030 — the first steps, an entry of the drawer until hidden or every step done.
const firstStepsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/first-steps",
  component: FirstStepsPage,
});

const designSystemRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/design-system",
  component: import.meta.env.DEV ? DesignSystemPage : () => null,
});

const routeTree = rootRoute.addChildren([
  indexRoute,
  profilesRoute,
  assetsRoute,
  accountsRoute,
  accountDetailsRoute,
  accountPerformanceRoute,
  globalPerformanceRoute,
  accountJournalRoute,
  transactionListRoute,
  addTransactionRoute,
  categoriesRoute,
  currencyRatesRoute,
  firstStepsRoute,
  designSystemRoute,
]);

export const router = createRouter({
  routeTree,
  history: createHashHistory(),
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
