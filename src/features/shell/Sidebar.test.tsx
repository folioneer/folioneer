import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useAppStore } from "@/lib/store";
import { Sidebar } from "./Sidebar";

const mockSearch = vi.hoisted(() => vi.fn((): Record<string, unknown> => ({})));
const mockNavigate = vi.hoisted(() => vi.fn());
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => mockNavigate,
  useRouterState: () => "/accounts",
  useSearch: () => mockSearch(),
}));
vi.mock("@/features/about", () => ({
  AboutModal: ({ isOpen }: { isOpen: boolean }) =>
    isOpen ? <div data-testid="about-modal" /> : null,
}));
vi.mock("@/features/settings", () => ({
  SettingsDialog: ({ isOpen, initialSection }: { isOpen: boolean; initialSection?: string }) =>
    isOpen ? <div data-testid="settings-dialog" data-section={initialSection ?? ""} /> : null,
}));
vi.mock("./SidebarVersion", () => ({ SidebarVersion: () => null }));
let mockProfileCount = 1;
vi.mock("./useProfileList", () => ({
  useProfileList: () => ({
    list: {
      profiles: Array.from({ length: mockProfileCount }, () => ({})),
      in_use: "default-profile",
    },
    error: null,
  }),
}));

describe("Sidebar", () => {
  // The header stacks over anything inside the drawer.
  it("opens Settings over the screen, outside the drawer", () => {
    render(<Sidebar isOpen toggleDrawer={vi.fn()} />);

    expect(screen.queryByTestId("settings-dialog")).toBeNull();
    fireEvent.click(document.getElementById("nav-settings") as HTMLElement);

    expect(screen.getByTestId("settings-dialog").closest("aside")).toBeNull();
  });

  // #1031 (the validated mock) — the report is asked from the drawer, above Settings, its icon
  // alone when the drawer is collapsed.
  it("asks for the problem report, above Settings", () => {
    render(<Sidebar isOpen={false} toggleDrawer={vi.fn()} />);
    const entry = document.getElementById("nav-problem-report") as HTMLElement;

    expect(entry.nextElementSibling?.id).toBe("nav-settings");
    expect(entry).toHaveAccessibleName("problem_report.action");
    expect(entry).toHaveTextContent("");
    fireEvent.click(entry);

    const target = mockNavigate.mock.calls.at(-1)?.[0] as
      | { search: (p: object) => object }
      | undefined;
    expect(target?.search({})).toEqual({ modal: "problem-report" });
  });

  // #768 (the validated mock) — the "Profiles" entry shows first, from two profiles on.
  it("shows the Profiles entry first from two profiles on", () => {
    mockProfileCount = 1;
    const { unmount } = render(<Sidebar isOpen toggleDrawer={vi.fn()} />);
    expect(document.getElementById("nav-profiles")).toBeNull();
    unmount();
    mockProfileCount = 2;
    render(<Sidebar isOpen toggleDrawer={vi.fn()} />);
    const entries = document.querySelectorAll("nav button[id^='nav-']");
    expect(entries[0]?.id).toBe("nav-profiles");
    mockProfileCount = 1;
  });

  // #1030 (the validated mock) — "First steps" shows first, with its count, while it is in the
  // drawer; hidden or finished, it is gone.
  it("shows the first steps entry first with its count while it is in the drawer", () => {
    useAppStore.setState({
      firstSteps: { account: true, holdings: false, prices: false, backup: false },
      firstStepsInMenu: true,
    });
    const { unmount } = render(<Sidebar isOpen toggleDrawer={vi.fn()} />);
    const entries = document.querySelectorAll("nav button[id^='nav-']");
    expect(entries[0]?.id).toBe("nav-first-steps");
    expect(document.getElementById("nav-first-steps-count")?.textContent).toBe("first_steps.count");
    unmount();

    useAppStore.setState({ firstStepsInMenu: false });
    render(<Sidebar isOpen toggleDrawer={vi.fn()} />);
    expect(document.getElementById("nav-first-steps")).toBeNull();
  });

  // #1030 — a page opens Settings on one of its sections through the URL; the params are cleared.
  it("opens Settings on the section a page asks for", () => {
    mockSearch.mockReturnValue({ modal: "settings", settingsSection: "prices" });
    render(<Sidebar isOpen toggleDrawer={vi.fn()} />);
    expect(screen.getByTestId("settings-dialog").getAttribute("data-section")).toBe("prices");
    expect(mockNavigate).toHaveBeenCalled();
    mockSearch.mockReturnValue({});
  });
});
