import { fireEvent, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
const mockNavigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => mockNavigate }));

const { FirstStepsEntry } = await import("./FirstStepsEntry");
const { useAppStore } = await import("@/lib/store");

describe("FirstStepsEntry (#1030)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
  });

  it("shows nothing while the entry is in the drawer", () => {
    useAppStore.setState({ firstStepsInMenu: true });
    render(<FirstStepsEntry onOpen={vi.fn()} />);
    expect(document.getElementById("settings-show-first-steps")).toBeNull();
  });

  // Hidden or finished: Settings › General brings it back and opens its page.
  it("brings the entry back to the drawer and opens its page", () => {
    useAppStore.setState({ firstStepsInMenu: false });
    const onOpen = vi.fn();
    render(<FirstStepsEntry onOpen={onOpen} />);
    fireEvent.click(document.getElementById("settings-show-first-steps") as HTMLElement);
    expect(useAppStore.getState().firstStepsInMenu).toBe(true);
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(mockNavigate).toHaveBeenCalledWith({ to: "/first-steps" });
  });
});
