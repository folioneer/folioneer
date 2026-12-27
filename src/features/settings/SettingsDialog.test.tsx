import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const setLanguage = vi.fn();
const toggleAutoRecordPrice = vi.fn();

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

vi.mock("@/lib/logger", () => ({ logger: { info: vi.fn(), error: vi.fn() } }));

vi.mock("./useSettings", () => ({
  useSettings: () => ({
    currentChoice: "auto",
    setLanguage,
    autoRecordPrice: false,
    toggleAutoRecordPrice,
    autoFetch: false,
    toggleAutoFetch: vi.fn(),
  }),
}));

// Each of these reads its own state and has its own tests.
vi.mock("./price_provider/PriceProviderSection", () => ({
  PriceProviderSection: () => <div data-testid="price-provider-mounted" />,
}));
vi.mock("./scheduled_fetch/ScheduledFetchSection", () => ({
  ScheduledFetchSection: () => <div data-testid="scheduled-fetch-section-mounted" />,
}));
vi.mock("./reference_currency/ReferenceCurrencySection", () => ({
  ReferenceCurrencySection: () => <div data-testid="reference-currency-section-mounted" />,
}));
vi.mock("./portfolio_country/PortfolioCountrySection", () => ({
  PortfolioCountrySection: () => <div data-testid="portfolio-country-section-mounted" />,
}));
vi.mock("./welcome_entry/WelcomeEntry", () => ({
  WelcomeEntry: ({ onOpen }: { onOpen: () => void }) => (
    <button type="button" id="settings-open-welcome" onClick={onOpen} />
  ),
}));
vi.mock("./first_steps_entry/FirstStepsEntry", () => ({
  FirstStepsEntry: () => <div data-testid="first-steps-entry-mounted" />,
}));
vi.mock("./backup/BackupSection", () => ({
  BackupSection: () => <div id="backup-section" />,
}));
vi.mock("./your_data/YourDataSection", () => ({
  YourDataSection: () => <div id="your-data-section" />,
}));
vi.mock("./agent_connection/AgentsAllowedSetting", () => ({
  AgentsAllowedSetting: () => <div data-testid="agents-allowed-mounted" />,
}));

const { SettingsDialog } = await import("./SettingsDialog");
const { useAppStore } = await import("@/lib/store");

const element = (id: string) => document.getElementById(id);
const open = (id: string) => fireEvent.click(element(id) as HTMLElement);

describe("SettingsDialog", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ hasExternalProvider: true });
  });

  it("shows nothing while closed", () => {
    render(<SettingsDialog isOpen={false} onClose={vi.fn()} />);

    expect(element("settings-dialog")).toBeNull();
  });

  it("opens on General: the language, the reference currency and the auto-record", () => {
    render(<SettingsDialog isOpen onClose={vi.fn()} />);

    expect(element("settings-section-general")).toHaveAttribute("aria-current", "true");
    expect(element("settings-language")).toBeInTheDocument();
    expect(screen.getByTestId("reference-currency-section-mounted")).toBeInTheDocument();
    expect(element("settings-auto-record-price")).toBeInTheDocument();
    expect(element("settings-auto-fetch")).toBeNull();
  });

  // #505 — General also holds the portfolio's country, and reopens the welcome, Settings
  // closing first.
  it("holds the portfolio's country and reopens the welcome", () => {
    const onClose = vi.fn();
    render(<SettingsDialog isOpen onClose={onClose} />);

    expect(screen.getByTestId("portfolio-country-section-mounted")).toBeInTheDocument();
    open("settings-open-welcome");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  // #1030 — General offers the first steps back; a page can open Settings on a section.
  it("offers the first steps on General, and opens on the section asked", () => {
    const { unmount } = render(<SettingsDialog isOpen onClose={vi.fn()} />);
    expect(screen.getByTestId("first-steps-entry-mounted")).toBeInTheDocument();
    unmount();

    render(<SettingsDialog isOpen onClose={vi.fn()} initialSection="agents" />);
    expect(screen.getByTestId("agents-allowed-mounted")).toBeInTheDocument();
  });

  it("the language is a list, and choosing in it sets the language", () => {
    render(<SettingsDialog isOpen onClose={vi.fn()} />);

    fireEvent.change(element("settings-language") as HTMLElement, { target: { value: "fr" } });

    expect(setLanguage).toHaveBeenCalledWith("fr");
  });

  it("offers German", () => {
    render(<SettingsDialog isOpen onClose={vi.fn()} />);

    fireEvent.change(element("settings-language") as HTMLElement, { target: { value: "de" } });

    expect(setLanguage).toHaveBeenCalledWith("de");
  });

  // MKT-050 — the toggle in General.
  it("switching the auto-record calls its setting", () => {
    render(<SettingsDialog isOpen onClose={vi.fn()} />);

    open("settings-auto-record-price");

    expect(toggleAutoRecordPrice).toHaveBeenCalledTimes(1);
  });

  // #509 (the validated mock) — "Your data" is the last section, and holds the export.
  it("lists Your data last, and opens it", () => {
    render(<SettingsDialog isOpen onClose={vi.fn()} />);

    const sections = Array.from(document.querySelectorAll("nav button")).map((button) => button.id);
    expect(sections.at(-1)).toBe("settings-section-your_data");
    open("settings-section-your_data");
    expect(element("backup-section")).toBeInTheDocument();
    expect(element("your-data-section")).toBeInTheDocument();
  });

  // SPF-010, MKT-120 — the fetch settings sit in Prices.
  it("shows one section at a time", () => {
    render(<SettingsDialog isOpen onClose={vi.fn()} />);

    open("settings-section-prices");
    expect(element("settings-section-prices")).toHaveAttribute("aria-current", "true");
    expect(element("settings-section-general")).not.toHaveAttribute("aria-current");
    expect(element("settings-auto-fetch")).toBeInTheDocument();
    expect(screen.getByTestId("scheduled-fetch-section-mounted")).toBeInTheDocument();
    expect(element("settings-language")).toBeNull();

    open("settings-section-agents");
    expect(screen.getByTestId("agents-allowed-mounted")).toBeInTheDocument();
    expect(element("settings-auto-fetch")).toBeNull();
  });

  // MKT-212, MKT-215, SPF-071 — with none chosen, Prices holds only the choice.
  it("shows only the price source with no External provider chosen", () => {
    useAppStore.setState({ hasExternalProvider: false });
    render(<SettingsDialog isOpen onClose={vi.fn()} />);

    open("settings-section-prices");

    expect(screen.getByTestId("price-provider-mounted")).toBeInTheDocument();
    expect(element("settings-auto-fetch")).toBeNull();
    expect(screen.queryByTestId("scheduled-fetch-section-mounted")).toBeNull();
  });

  // #1077 — Settings offers these four sections and no other.
  it("offers its four sections and no other", () => {
    render(<SettingsDialog isOpen onClose={vi.fn()} />);

    const sections = Array.from(document.querySelectorAll("nav button")).map((button) => button.id);
    expect(sections).toEqual([
      "settings-section-general",
      "settings-section-prices",
      "settings-section-agents",
      "settings-section-your_data",
    ]);
  });

  it("closes from its button", () => {
    const onClose = vi.fn();
    render(<SettingsDialog isOpen onClose={onClose} />);

    open("settings-close");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("reopens on General", () => {
    const { rerender } = render(<SettingsDialog isOpen onClose={vi.fn()} />);
    open("settings-section-agents");

    rerender(<SettingsDialog isOpen={false} onClose={vi.fn()} />);
    rerender(<SettingsDialog isOpen onClose={vi.fn()} />);

    expect(element("settings-section-general")).toHaveAttribute("aria-current", "true");
  });
});
