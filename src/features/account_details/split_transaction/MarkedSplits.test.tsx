import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { MarkedSplits } from "./MarkedSplits";

const { mockRemoveSplitMark } = vi.hoisted(() => ({ mockRemoveSplitMark: vi.fn() }));

vi.mock("./gateway", () => ({
  splitGateway: { removeSplitMark: (...args: unknown[]) => mockRemoveSplitMark(...args) },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

const MARKS = [
  { date: "2022-07-18", new: 20, old: 1 },
  { date: "2026-06-12", new: 11, old: 10 },
];

const restoreButton = (date: string) => {
  const button = document.getElementById(`split-trx-restore-split-mark-${date}`);
  if (!button) throw new Error(`the restore action of ${date} is missing`);
  return button;
};

describe("MarkedSplits (mock #878, MKT-236)", () => {
  const onRestored = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    mockRemoveSplitMark.mockResolvedValue({ status: "ok", data: null });
  });

  const renderSection = (marks = MARKS) =>
    render(
      <MarkedSplits
        accountId="account-1"
        assetId="asset-1"
        marks={marks}
        onRestored={onRestored}
      />,
    );

  it("is absent when no split is marked", () => {
    renderSection([]);
    expect(document.getElementById("split-trx-marked-splits")).toBeNull();
  });

  it("lists each marked split with its own restore action", () => {
    renderSection();
    expect(screen.getByText("mkt.marked_split.title")).toBeInTheDocument();
    expect(document.getElementById("split-trx-marked-split-2022-07-18")).toBeTruthy();
    expect(document.getElementById("split-trx-marked-split-2026-06-12")).toBeTruthy();
    expect(restoreButton("2022-07-18")).toBeEnabled();
    expect(restoreButton("2026-06-12")).toBeEnabled();
  });

  it("removes the mark of the split restored, then has the details read again", async () => {
    renderSection();
    fireEvent.click(restoreButton("2026-06-12"));
    await waitFor(() => expect(onRestored).toHaveBeenCalledTimes(1));
    expect(mockRemoveSplitMark).toHaveBeenCalledWith("account-1", "asset-1", "2026-06-12");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("says a refusal, and has the details read again all the same (MKT-237)", async () => {
    mockRemoveSplitMark.mockResolvedValue({ status: "error", error: { code: "SplitNotMarked" } });
    renderSection();
    fireEvent.click(restoreButton("2026-06-12"));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("error.SplitNotMarked");
    expect(onRestored).toHaveBeenCalledTimes(1);
  });

  it("keeps a refusal said once its split has left the list", async () => {
    mockRemoveSplitMark.mockResolvedValue({ status: "error", error: { code: "SplitNotMarked" } });
    const { rerender } = renderSection(MARKS.slice(1));
    fireEvent.click(restoreButton("2026-06-12"));
    await screen.findByRole("alert");

    rerender(
      <MarkedSplits accountId="account-1" assetId="asset-1" marks={[]} onRestored={onRestored} />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("error.SplitNotMarked");
  });

  it("says an unknown error when the call itself fails", async () => {
    mockRemoveSplitMark.mockRejectedValue(new Error("the window lost its backend"));
    renderSection();
    fireEvent.click(restoreButton("2026-06-12"));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("error.Unknown");
  });
});
