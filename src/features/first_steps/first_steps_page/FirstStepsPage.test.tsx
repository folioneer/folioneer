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
  progress: steps ? { done: 0, total: 3 } : null,
  readOnly,
  open,
  hide,
});

describe("FirstStepsPage (#1030, the validated mock)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // FST-011-E1, FST-014-E1 — a new portfolio: three steps, none done; the holdings wait for an
  // account.
  it("lists three steps, the holdings waiting for the first account", () => {
    mockPage = page({ account: false, holdings: false, prices: false, backup: null });
    render(<FirstStepsPage />);
    expect(document.querySelectorAll("#first-steps li")).toHaveLength(3);
    expect(element("first-steps-progress")).not.toBeNull();
    expect(element("first-steps-action-opening-balance")).toBeDisabled();
    fireEvent.click(element("first-steps-action-create-account") as HTMLElement);
    expect(open).toHaveBeenCalledWith("create-account");
  });

  // FST-011-E2 — a step done says "Done" and offers nothing more.
  it("marks a done step and offers nothing for it", () => {
    mockPage = page({ account: true, holdings: false, prices: false, backup: null });
    render(<FirstStepsPage />);
    expect(element("first-steps-account-done")).not.toBeNull();
    expect(element("first-steps-action-create-account")).toBeNull();
    expect(element("first-steps-action-opening-balance")).toBeEnabled();
    fireEvent.click(element("first-steps-action-price-source") as HTMLElement);
    expect(open).toHaveBeenCalledWith("price-source");
  });

  // DEM-020 — in the demo the steps show with no action.
  it("offers no action while the demo is open", () => {
    mockPage = page({ account: false, holdings: false, prices: false, backup: null }, true);
    render(<FirstStepsPage />);
    expect(document.querySelectorAll("[id^='first-steps-action-']")).toHaveLength(0);
  });

  it("hides the entry from the menu", () => {
    mockPage = page(null);
    render(<FirstStepsPage />);
    fireEvent.click(element("first-steps-hide") as HTMLElement);
    expect(hide).toHaveBeenCalledTimes(1);
  });
});
