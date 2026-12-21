import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { logger } from "@/lib/logger";
import { useReceivableAssets } from "./useReceivableAssets";

const { mockGetNonCashAssets, mockShowSnackbar } = vi.hoisted(() => ({
  mockGetNonCashAssets: vi.fn(),
  mockShowSnackbar: vi.fn(),
}));

vi.mock("../gateway", () => ({
  accountDetailsGateway: {
    getNonCashAssets: mockGetNonCashAssets,
    subscribeToEvents: () => Promise.resolve(() => {}),
  },
}));
vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({
  useSnackbar: () => mockShowSnackbar,
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("useReceivableAssets (#1193)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it.each([
    [
      "refused",
      () =>
        mockGetNonCashAssets.mockResolvedValue({
          status: "error",
          error: { code: "DatabaseError" },
        }),
    ],
    ["thrown", () => mockGetNonCashAssets.mockRejectedValue(new Error("ipc closed"))],
  ])("logs and tells a read that is %s", async (_, fail) => {
    fail();
    const { result } = renderHook(() => useReceivableAssets(true));

    await waitFor(() =>
      expect(mockShowSnackbar).toHaveBeenCalledWith("share_exchange.error_assets_unread", "error"),
    );
    expect(logger.error).toHaveBeenCalled();
    expect(result.current).toEqual([]);
  });
});
