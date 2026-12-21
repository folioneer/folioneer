import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { logger } from "@/lib/logger";
import { useProfileChoices } from "./useProfileChoices";

const { mockListProfiles } = vi.hoisted(() => ({ mockListProfiles: vi.fn() }));

vi.mock("../gateway", () => ({
  accountGateway: {
    listProfiles: mockListProfiles,
    subscribeToEvents: () => Promise.resolve(() => {}),
  },
}));
vi.mock("@/lib/logger", () => ({
  logger: { error: vi.fn(), info: vi.fn(), warn: vi.fn() },
}));

describe("useProfileChoices (#1193)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("logs and tells a read that throws", async () => {
    mockListProfiles.mockRejectedValue(new Error("ipc closed"));
    const { result } = renderHook(() => useProfileChoices());

    await waitFor(() => expect(result.current.error).toEqual({ key: "error.Unknown" }));
    expect(logger.error).toHaveBeenCalled();
    expect(result.current.list).toBeNull();
  });

  it("logs and tells a read that is refused", async () => {
    mockListProfiles.mockResolvedValue({ status: "error", error: { code: "DatabaseError" } });
    const { result } = renderHook(() => useProfileChoices());

    await waitFor(() => expect(result.current.error).toEqual({ key: "error.DatabaseError" }));
    expect(logger.error).toHaveBeenCalled();
  });
});
