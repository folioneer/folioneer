import { fireEvent, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { UseFirstStepsPageResult } from "./useFirstStepsPage";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("@/lib/logger", () => ({ logger: { info: vi.fn() } }));
const open = vi.fn();
const hide = vi.fn();
let mockPage: UseFirstStepsPageResult;
vi.mock("./useFirstStepsPage", () => ({ useFirstStepsPage: () => mockPage }));

const { FirstStepsPage } = await import("./FirstStepsPage");

const element = (id: string) => document.getElementById(id);
const page = (
  steps: UseFirstStepsPageResult["steps"],
  readOnly = false,
): UseFirstStepsPageResult => ({
  steps,
  progress: steps ? { done: 0, total: 4 } : null,
  readOnly,
  open,
  hide,
});

describe("FirstStepsPage (#1030, the validated mock)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // FST-011-E1 — a new portfolio: four steps, none done; the holdings wait for an account.
  it("lists four steps, the holdings waiting for the first account", () => {
    mockPage = page({ account: false, holdings: false, prices: false, backup: false });
    render(<FirstStepsPage />);
    expect(document.querySelectorAll("#first-steps li")).toHaveLength(4);
    expect(element("first-steps-progress")).not.toBeNull();
    expect(element("first-steps-action-opening-balance")).toBeDisabled();
    fireEvent.click(element("first-steps-action-create-account") as HTMLElement);
    expect(open).toHaveBeenCalledWith("create-account");
  });

  // FST-011-E2 — a step done says "Done" and offers nothing more.
  it("marks a done step and offers nothing for it", () => {
    mockPage = page({ account: true, holdings: false, prices: false, backup: false });
    render(<FirstStepsPage />);
    expect(element("first-steps-account-done")).not.toBeNull();
    expect(element("first-steps-action-create-account")).toBeNull();
    expect(element("first-steps-action-opening-balance")).toBeEnabled();
    fireEvent.click(element("first-steps-action-price-source") as HTMLElement);
    expect(open).toHaveBeenCalledWith("price-source");
  });

  // #1556 — the agent is one way among others to bring the holdings in: its own line, no step.
  it("offers an AI agent on its own line of the holdings step", () => {
    mockPage = page({ account: true, holdings: false, prices: false, backup: false });
    render(<FirstStepsPage />);
    const line = element("first-steps-agent") as HTMLElement;
    expect(line).toHaveTextContent(/first_steps\.agent_text(?!_)/);
    expect(element("first-steps-holdings")).toContainElement(line);
    expect(document.querySelectorAll("#first-steps li")).toHaveLength(4);
    fireEvent.click(element("first-steps-action-agent") as HTMLElement);
    expect(open).toHaveBeenCalledWith("agent");
  });

  // FST-S1, #1680 (the validated mock) — an AI agent can create the account: with none, its line is
  // in the first step and can be used; the holdings' own actions still wait.
  it("offers an AI agent in the account step while there is no account", () => {
    mockPage = page({ account: false, holdings: false, prices: false, backup: false });
    render(<FirstStepsPage />);
    const line = element("first-steps-agent") as HTMLElement;
    expect(element("first-steps-account")).toContainElement(line);
    expect(line).toHaveTextContent("first_steps.agent_text_no_account");
    for (const waiting of ["opening-balance", "available-cash", "import", "by-hand"]) {
      expect(element(`first-steps-action-${waiting}`)).toBeDisabled();
    }
    fireEvent.click(element("first-steps-action-agent") as HTMLElement);
    expect(open).toHaveBeenCalledWith("agent");
  });

  // FST-014, #508 (the validated mock) — the backup step opens its screen until it is done.
  it("offers a backup until one is saved", () => {
    const steps = { account: true, holdings: true, prices: true };
    mockPage = page({ ...steps, backup: false });
    const { unmount } = render(<FirstStepsPage />);
    fireEvent.click(element("first-steps-action-backup") as HTMLElement);
    expect(open).toHaveBeenCalledWith("backup");
    unmount();

    mockPage = page({ ...steps, backup: true });
    render(<FirstStepsPage />);
    expect(element("first-steps-backup-done")).not.toBeNull();
    expect(element("first-steps-action-backup")).toBeNull();
  });

  // DEM-020 — in the demo the steps show with no action.
  it("offers no action while the demo is open", () => {
    mockPage = page({ account: false, holdings: false, prices: false, backup: false }, true);
    render(<FirstStepsPage />);
    expect(document.querySelectorAll("[id^='first-steps-action-']")).toHaveLength(0);
    expect(element("first-steps-agent")).toBeNull();
  });

  // #1671 (the validated mock)
  it("offers to enter the available cash, once there is an account", () => {
    mockPage = page({ account: false, holdings: false, prices: false, backup: false });
    const { unmount } = render(<FirstStepsPage />);
    expect(element("first-steps-action-available-cash")).toBeDisabled();
    unmount();
    mockPage = page({ account: true, holdings: false, prices: false, backup: false });
    render(<FirstStepsPage />);
    fireEvent.click(element("first-steps-action-available-cash") as HTMLElement);
    expect(open).toHaveBeenCalledWith("available-cash");
  });

  it("hides the entry from the menu", () => {
    mockPage = page(null);
    render(<FirstStepsPage />);
    fireEvent.click(element("first-steps-hide") as HTMLElement);
    expect(hide).toHaveBeenCalledTimes(1);
  });
});
