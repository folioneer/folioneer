import { useNavigate, useRouterState, useSearch } from "@tanstack/react-router";
import { Info, Menu, MessageSquareWarning, Settings, X } from "lucide-react";
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { AboutModal } from "@/features/about";
import { SettingsDialog } from "@/features/settings";
import { firstStepsProgress } from "@/lib/firstSteps";
import { logger } from "@/lib/logger";
import { patchModalSearch } from "@/lib/modalSearch";
import { useAppStore } from "@/lib/store";
import { IconButton } from "@/ui/components";
import { NavigationItem } from "@/ui/components/navigation/NavigationItem";
import { BrandMark } from "./BrandMark";
import { FIRST_STEPS_NAV_ITEM, NAV_ITEMS, PROFILES_NAV_ITEM } from "./navItems";
import { SidebarVersion } from "./SidebarVersion";
import { useProfileList } from "./useProfileList";

interface SidebarProps {
  isOpen: boolean;
  toggleDrawer: () => void;
}

export function Sidebar({ isOpen, toggleDrawer }: SidebarProps) {
  const { t } = useTranslation("common");
  const appVersion = useAppStore((state) => state.appVersion);
  const distributionChannel = useAppStore((state) => state.distributionChannel);
  const navigate = useNavigate();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const [aboutOpen, setAboutOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsSection, setSettingsSection] = useState<string | undefined>(undefined);
  // #1030 — "First steps", first in the drawer with its count, until hidden or every step done.
  const steps = useAppStore((state) => state.firstSteps);
  const firstStepsInMenu = useAppStore((state) => state.firstStepsInMenu);
  const firstSteps = firstStepsInMenu && steps ? firstStepsProgress(steps) : null;
  // #1030 — `?modal=settings&settingsSection=…`: a page opens Settings on one of its sections.
  const search = useSearch({ strict: false }) as Record<string, unknown>;
  const askedSection =
    search.modal === "settings"
      ? typeof search.settingsSection === "string"
        ? search.settingsSection
        : ""
      : null;
  useEffect(() => {
    if (askedSection === null) return;
    setSettingsSection(askedSection || undefined);
    setSettingsOpen(true);
    patchModalSearch(navigate, { modal: undefined, settingsSection: undefined }, { replace: true });
  }, [askedSection, navigate]);
  // #768 (the validated mock) — the "Profiles" entry, first, from two profiles on.
  const navItems =
    (useProfileList().list?.profiles.length ?? 0) > 1
      ? [PROFILES_NAV_ITEM, ...NAV_ITEMS]
      : NAV_ITEMS;

  useEffect(() => {
    logger.info("[Sidebar] mounted");
  }, []);

  return (
    <aside
      className={`
        relative z-50 h-full bg-m3-surface-container-high drawer-transition
        ${isOpen ? "w-80" : "w-20"}
        overflow-hidden flex flex-col shrink-0
      `}
    >
      <div className="p-4 flex items-center h-16">
        <IconButton
          id="sidebar-toggle"
          variant="ghost"
          shape="round"
          size="md"
          icon={isOpen ? <X size={24} /> : <Menu size={24} />}
          aria-label={isOpen ? t("shell.sidebar_collapse") : t("shell.sidebar_expand")}
          onClick={toggleDrawer}
          className={!isOpen ? "mx-auto" : undefined}
        />
        {isOpen && (
          <div className="ml-2">
            <BrandMark size="md" />
          </div>
        )}
      </div>

      <nav className="flex-1 px-3 mt-2 space-y-1">
        {firstSteps && (
          <button
            type="button"
            id="nav-first-steps"
            onClick={() => navigate({ to: FIRST_STEPS_NAV_ITEM.path })}
            aria-label={t(FIRST_STEPS_NAV_ITEM.labelKey)}
            className={`
              w-full m3-navigation-item
              ${pathname === FIRST_STEPS_NAV_ITEM.path ? "m3-navigation-item-active" : ""}
              ${!isOpen && "justify-center px-0"}
            `}
          >
            <FIRST_STEPS_NAV_ITEM.icon size={24} />
            {isOpen && (
              <>
                <span className="flex-1 text-left">{t(FIRST_STEPS_NAV_ITEM.labelKey)}</span>
                <span
                  id="nav-first-steps-count"
                  className="rounded-full bg-m3-primary px-2 py-0.5 text-xs font-medium text-m3-on-primary"
                >
                  {t("first_steps.count", firstSteps)}
                </span>
              </>
            )}
          </button>
        )}
        {navItems.map((item) => {
          const isActive = pathname === item.path || pathname.startsWith(`${item.path}/`);
          const label = t(item.labelKey);
          return (
            <button
              type="button"
              key={item.path}
              id={`nav-${item.path.slice(1).replace(/\//g, "-")}`}
              onClick={() => navigate({ to: item.path })}
              aria-label={label}
              className={`
                w-full m3-navigation-item
                ${isActive ? "m3-navigation-item-active" : ""}
                ${!isOpen && "justify-center px-0"}
              `}
            >
              <item.icon size={24} />
              {isOpen && <span>{label}</span>}
            </button>
          );
        })}

        <NavigationItem
          id="nav-about"
          icon={Info}
          label={t("nav.about")}
          isOpen={isOpen}
          onClick={() => setAboutOpen(true)}
        />
      </nav>

      <nav aria-label={t("nav.settings")} className="px-3 pb-2 space-y-1">
        <NavigationItem
          id="nav-problem-report"
          icon={MessageSquareWarning}
          label={t("problem_report.action")}
          isOpen={isOpen}
          onClick={() => patchModalSearch(navigate, { modal: "problem-report" })}
        />
        <NavigationItem
          id="nav-settings"
          icon={Settings}
          label={t("nav.settings")}
          isOpen={isOpen}
          isActive={settingsOpen}
          onClick={() => {
            setSettingsSection(undefined);
            setSettingsOpen(true);
          }}
        />
      </nav>

      <SidebarVersion
        appVersion={appVersion}
        distributionChannel={distributionChannel}
        isOpen={isOpen}
      />

      {/* On the body: the header stacks over anything inside the drawer. */}
      {createPortal(
        <>
          <AboutModal isOpen={aboutOpen} onClose={() => setAboutOpen(false)} />
          <SettingsDialog
            isOpen={settingsOpen}
            onClose={() => setSettingsOpen(false)}
            initialSection={settingsSection}
          />
        </>,
        document.body,
      )}
    </aside>
  );
}
