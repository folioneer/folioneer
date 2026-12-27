import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { useAppStore } from "@/lib/store";
import { FIRST_STEPS_NAV_ITEM, NAV_ITEMS, PROFILES_NAV_ITEM } from "./navItems";

interface HeaderConfig {
  title: string;
  onBack?: () => void;
}

export function useHeaderConfig(): HeaderConfig {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const location = useRouterState({ select: (s) => s.location });
  const accounts = useAppStore((s) => s.accounts);

  const { pathname, searchStr } = location;
  const accountTitle = (id: string) =>
    accounts.find((account) => account.id === id)?.name ?? t("account_details.title");

  // /accounts/$accountId/transactions/$assetId
  const txAccountId = pathname.match(/^\/accounts\/([^/]+)\/transactions\/([^/]+)$/)?.[1];
  if (txAccountId) {
    // TXL-015 — Back goes to the account the list's filter selected, else the route's.
    const backAccountId = new URLSearchParams(searchStr).get("selectedAccountId") ?? txAccountId;
    return {
      title: t("transaction.list_title"),
      onBack: () => navigate({ to: "/accounts/$accountId", params: { accountId: backAccountId } }),
    };
  }

  // /accounts/$accountId
  const accountId = pathname.match(/^\/accounts\/([^/]+)$/)?.[1];
  if (accountId) {
    return {
      title: accountTitle(accountId),
      onBack: () => navigate({ to: "/accounts" }),
    };
  }

  // /accounts/$accountId/performance, /accounts/$accountId/journal — each page names itself
  // and holds its way back.
  const pageAccountId = pathname.match(/^\/accounts\/([^/]+)\/(?:performance|journal)$/)?.[1];
  if (pageAccountId) return { title: accountTitle(pageAccountId) };

  // /transactions/new
  if (pathname === "/transactions/new") {
    const params = new URLSearchParams(searchStr);
    const prefillAccountId = params.get("prefillAccountId") ?? undefined;
    return {
      title: t("transaction.add_modal_title"),
      onBack: () => {
        if (prefillAccountId) {
          navigate({
            to: "/accounts/$accountId",
            params: { accountId: prefillAccountId },
          });
        } else {
          navigate({
            to: "/assets",
            search: { createNew: undefined, returnPath: undefined },
          });
        }
      },
    };
  }

  // #768 — the profiles overview
  if (pathname === PROFILES_NAV_ITEM.path) return { title: t(PROFILES_NAV_ITEM.labelKey) };
  if (pathname === FIRST_STEPS_NAV_ITEM.path) return { title: t(FIRST_STEPS_NAV_ITEM.labelKey) };

  // Top-level nav items
  const exact = NAV_ITEMS.find((item) => item.path === pathname);
  if (exact) return { title: t(exact.labelKey) };
  const parent = NAV_ITEMS.find(
    (item) => item.path !== "/" && pathname.startsWith(`${item.path}/`),
  );
  return { title: parent ? t(parent.labelKey) : "" };
}
