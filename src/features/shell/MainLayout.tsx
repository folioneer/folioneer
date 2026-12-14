import { useEffect, useState } from "react";
import { UpdateBanner, useUpdateBanner } from "@/features/update";
import { logger } from "@/lib/logger";
import { selectDemoOpen, useAppStore } from "@/lib/store";
import { Snackbar } from "@/ui/components";
import { Content } from "./Content";
import { DemoBanner } from "./demo_banner/DemoBanner";
import { FailedUpdateBanner } from "./failed_update_banner/FailedUpdateBanner";
import { useFeeGeneration } from "./fee_generation/useFeeGeneration";
import { Header } from "./Header";
import { PriceFetchProgressBar } from "./PriceFetchProgressBar";
import { RestoredBanner } from "./restored_banner/RestoredBanner";
import { Sidebar } from "./Sidebar";

interface MainLayoutProps {
  children: React.ReactNode;
}

export function MainLayout({ children }: MainLayoutProps) {
  const [isDrawerOpen, setDrawerOpen] = useState(() => {
    const saved = localStorage.getItem("drawer_open");
    return saved === null ? true : saved === "true";
  });

  useEffect(() => {
    logger.info("[MainLayout] mounted");
  }, []);

  useEffect(() => {
    localStorage.setItem("drawer_open", isDrawerOpen.toString());
  }, [isDrawerOpen]);

  // R4 — banner is part of permanent shell layout, visible on all pages
  const updateBannerData = useUpdateBanner();

  // FEE-040 — apply due recurring management-fee deductions once on app start.
  useFeeGeneration();

  // DEM-016, BAK-026 — opening or leaving the demo and a restore change the portfolio read: the
  // page is mounted again, so every screen reads it afresh; so is the header after a restore.
  const demoOpen = useAppStore(selectDemoOpen);
  const restores = useAppStore((state) => state.restores);

  return (
    <div className="flex h-screen overflow-hidden bg-m3-surface">
      <Sidebar isOpen={isDrawerOpen} toggleDrawer={() => setDrawerOpen(!isDrawerOpen)} />

      {/* Main Container */}
      <div className="flex-1 flex flex-col min-w-0">
        <Header key={restores} />

        {/* MKT-180 — market-price fetch progress, visible on every page */}
        <PriceFetchProgressBar />

        {/* R3, R4 — update banner between header and content */}
        <UpdateBanner data={updateBannerData} />

        {/* UPD-047 — a restore made before the portfolio was open, told once */}
        <RestoredBanner />

        {/* UPD-047 — an update that failed, told once by the version used before */}
        <FailedUpdateBanner />

        {/* DEM-012 — the demo's banner, with the way back to the user's portfolio */}
        <DemoBanner />

        <Content key={demoOpen ? "demo" : `portfolio-${restores}`}>{children}</Content>
      </div>

      <Snackbar />
    </div>
  );
}
