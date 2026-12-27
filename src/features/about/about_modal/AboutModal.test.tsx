import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
const navigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => navigate }));
vi.mock("../about_page/useAboutPage", () => ({
  useAboutPage: () => ({ checkStatus: "idle", handleCheckForUpdate: vi.fn() }),
}));

const { AboutModal } = await import("./AboutModal");
const { useAppStore } = await import("@/lib/store");

describe("AboutModal — the build's channel beside its version (UPD-030)", () => {
  afterEach(() => {
    useAppStore.setState({ distributionChannel: null });
  });

  it("shows no channel for a build of none", () => {
    useAppStore.setState({ appVersion: "0.2.0", distributionChannel: null });
    render(<AboutModal isOpen onClose={vi.fn()} />);

    expect(screen.queryByTestId("about-channel")).toBeNull();
  });

  it("names the alpha (UPD-S12)", () => {
    useAppStore.setState({ appVersion: "0.2.0", distributionChannel: "alpha" });
    render(<AboutModal isOpen onClose={vi.fn()} />);

    expect(screen.getByTestId("about-channel")).toHaveTextContent("about.channel_alpha");
  });

  it("leaves its place to the release notes, read again on demand (WNW-080)", () => {
    const close = vi.fn();
    render(<AboutModal isOpen onClose={close} />);
    fireEvent.click(document.getElementById("about-whats-new") as HTMLElement);

    expect(close).toHaveBeenCalledTimes(1);
    const target = navigate.mock.calls.at(-1)?.[0] as { search: (p: object) => object } | undefined;
    expect(target?.search({})).toEqual({ modal: "whats-new" });
  });

  it("leaves its place to the problem report (#1031)", () => {
    const close = vi.fn();
    render(<AboutModal isOpen onClose={close} />);
    fireEvent.click(document.getElementById("about-problem-report") as HTMLElement);

    expect(close).toHaveBeenCalledTimes(1);
    const target = navigate.mock.calls.at(-1)?.[0] as { search: (p: object) => object } | undefined;
    expect(target?.search({})).toEqual({ modal: "problem-report" });
  });
});
