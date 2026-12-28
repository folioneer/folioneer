import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { HoldingDetail } from "@/bindings";
import { useSplitActions } from "./useSplitActions";

const { mockAddSplitMark, mockShowSnackbar } = vi.hoisted(() => ({
  mockAddSplitMark: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("../split_transaction/gateway", () => ({
  splitGateway: { addSplitMark: (...args: unknown[]) => mockAddSplitMark(...args) },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));

const MARK = { date: "2026-06-12", new: 11, old: 10 };

const holding = (marked: (typeof MARK)[]) =>
  ({
    asset_id: "asset-1",
    asset_name: "Ardent Industries SA",
    marked_splits: marked,
  }) as HoldingDetail;

describe("useSplitActions — a split marked as handled (MKT-235)", () => {
  const retry = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    mockAddSplitMark.mockResolvedValue({ status: "ok", data: null });
  });

  const renderActions = (isClosedToRecording = false, holdingDetails = [holding([])]) =>
    renderHook(
      (props: { holdingDetails: HoldingDetail[] }) =>
        useSplitActions({ accountId: "account-1", isClosedToRecording, retry, ...props }),
      { initialProps: { holdingDetails } },
    );

  it("marks the split in the account, then reads the details again", async () => {
    const { result } = renderActions();
    await act(() => result.current.handleSplitMark("asset-1", "2026-06-12"));
    expect(mockAddSplitMark).toHaveBeenCalledWith("account-1", "asset-1", "2026-06-12");
    expect(retry).toHaveBeenCalledTimes(1);
    expect(mockShowSnackbar).not.toHaveBeenCalled();
  });

  it("says a refusal and reads the details again: the row was behind (MKT-237)", async () => {
    mockAddSplitMark.mockResolvedValue({ status: "error", error: { code: "SplitNotUnrecorded" } });
    const { result } = renderActions();
    await act(() => result.current.handleSplitMark("asset-1", "2026-06-12"));
    expect(mockShowSnackbar).toHaveBeenCalledWith("error.SplitNotUnrecorded", "error");
    expect(retry).toHaveBeenCalledTimes(1);
  });

  it("ignores a second click on the same split while the first is answered", async () => {
    let answer: (value: unknown) => void = () => {};
    mockAddSplitMark.mockReturnValue(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    const { result } = renderActions();
    let first: Promise<void> = Promise.resolve();
    act(() => {
      first = result.current.handleSplitMark("asset-1", "2026-06-12");
    });
    await act(() => result.current.handleSplitMark("asset-1", "2026-06-12"));
    expect(mockAddSplitMark).toHaveBeenCalledTimes(1);

    answer({ status: "ok", data: null });
    await act(() => first);
    expect(retry).toHaveBeenCalledTimes(1);

    await act(() => result.current.handleSplitMark("asset-1", "2026-06-12"));
    expect(mockAddSplitMark).toHaveBeenCalledTimes(2);
  });

  it("says an unknown error when the call itself fails", async () => {
    mockAddSplitMark.mockRejectedValue(new Error("the window lost its backend"));
    const { result } = renderActions();
    await act(() => result.current.handleSplitMark("asset-1", "2026-06-12"));
    expect(mockShowSnackbar).toHaveBeenCalledWith("error.Unknown", "error");
  });

  it("marks nothing in an archived account", async () => {
    const { result } = renderActions(true);
    await act(() => result.current.handleSplitMark("asset-1", "2026-06-12"));
    expect(mockAddSplitMark).not.toHaveBeenCalled();
    expect(retry).not.toHaveBeenCalled();
  });

  it("gives the open form the holding's marked splits as the details read them now (MKT-236)", () => {
    const { result, rerender } = renderActions(false, [holding([MARK])]);
    act(() => result.current.handleSplitOpen("asset-1"));
    expect(result.current.splitTarget?.markedSplits).toEqual([MARK]);

    rerender({ holdingDetails: [holding([])] });
    expect(result.current.splitTarget?.markedSplits).toEqual([]);
    expect(result.current.splitTarget?.assetName).toBe("Ardent Industries SA");
  });

  it("reads the details again once a mark is removed from the form", () => {
    const { result } = renderActions();
    act(() => result.current.handleSplitMarkRestored());
    expect(retry).toHaveBeenCalledTimes(1);
  });
});
