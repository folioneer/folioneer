import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const language = vi.hoisted(() => ({ value: "fr" }));
vi.mock("react-i18next", () => {
  const t = (key: string) => key;
  return { useTranslation: () => ({ t, i18n: { language: language.value } }) };
});
vi.mock("@/lib/logger", () => ({ logger: { error: vi.fn() } }));
const gateway = vi.hoisted(() => ({ openGuide: vi.fn() }));
vi.mock("../gateway", () => ({ problemReportGateway: gateway }));

const { GuideLink } = await import("./GuideLink");

describe("GuideLink (#1032)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    gateway.openGuide.mockResolvedValue({ status: "ok", data: null });
  });

  it.each([
    ["fr", true],
    ["en", false],
    ["de", false],
  ])("opens the guide from a window in %s", async (shown, inFrench) => {
    language.value = shown;
    render(<GuideLink id="guide" />);
    fireEvent.click(screen.getByRole("button", { name: "guide.read" }));
    await waitFor(() => expect(gateway.openGuide).toHaveBeenCalledWith(inFrench));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says where the guide is when it did not open, until it does", async () => {
    gateway.openGuide
      .mockResolvedValueOnce({ status: "error", error: { code: "NotOpened" } })
      .mockRejectedValueOnce(new Error("no answer"));
    render(<GuideLink id="guide" />);
    const link = screen.getByRole("button", { name: "guide.read" });
    for (const _refusal of ["answered", "thrown"]) {
      fireEvent.click(link);
      expect(await screen.findByRole("alert")).toHaveTextContent("guide.not_opened");
    }
    fireEvent.click(link);
    await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
  });
});
