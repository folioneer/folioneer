import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useProfileChip } from "./useProfileChip";

const mockList = vi.fn();
const mockSetInUse = vi.fn();
const mockAgents = vi.fn();
let emit: (type: string) => void = () => {};
vi.mock("../gateway", () => ({
  getAgentConnectionState: () => mockAgents(),
  listProfiles: () => mockList(),
  setProfileInUse: (...args: unknown[]) => mockSetInUse(...args),
  onProfilesChanged: (callback: () => void) => {
    emit = () => callback();
    return Promise.resolve(() => {});
  },
}));
const mockNavigate = vi.fn();
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => mockNavigate }));

const twoProfiles = {
  status: "ok",
  data: {
    profiles: [
      { profile: { id: "default-profile", name: null }, account_count: 2, removable: false },
      { profile: { id: "p-1", name: "Parent" }, account_count: 0, removable: true },
    ],
    in_use: "default-profile",
  },
};

describe("useProfileChip", () => {
  beforeEach(() => {
    mockList.mockReset();
    mockSetInUse.mockReset();
    mockNavigate.mockReset();
    mockList.mockResolvedValue(twoProfiles);
    mockAgents.mockResolvedValue({ sessions: [] });
  });

  // PFL-012 / PFL-023 — the profiles and the one in use, read again on ProfileUpdated.
  it("reads the profiles and the one in use, again on ProfileUpdated", async () => {
    const { result } = renderHook(() => useProfileChip());
    await waitFor(() => expect(result.current.inUse?.id).toBe("default-profile"));
    expect(result.current.profiles).toHaveLength(2);
    act(() => emit("ProfileUpdated"));
    await waitFor(() => expect(mockList).toHaveBeenCalledTimes(2));
  });

  // PFL-032 / PFL-032A — another profile is chosen and the window returns to the account
  // list; the one in use chosen again calls nothing.
  it("chooses another profile, never the one in use again", async () => {
    mockSetInUse.mockResolvedValue({ status: "ok", data: null });
    const { result } = renderHook(() => useProfileChip());
    await waitFor(() => expect(result.current.inUse).not.toBeNull());
    await act(async () => {
      await result.current.choose("default-profile");
    });
    expect(mockSetInUse).not.toHaveBeenCalled();
    await act(async () => {
      await result.current.choose("p-1");
    });
    expect(mockSetInUse).toHaveBeenCalledWith("p-1");
    expect(mockNavigate).toHaveBeenCalledWith({ to: "/accounts" });
  });

  // AGT-100D / AGT-S16 — while an AI agent is connected another profile is asked first: given
  // up, nothing changes; confirmed, it is chosen.
  it("asks before another profile disconnects an AI agent", async () => {
    mockSetInUse.mockResolvedValue({ status: "ok", data: null });
    mockAgents.mockResolvedValue({ sessions: [{ client: "Claude" }, { client: "Codex" }] });
    const { result } = renderHook(() => useProfileChip());
    await waitFor(() => expect(result.current.inUse).not.toBeNull());
    await act(async () => {
      await result.current.choose("p-1");
    });
    expect(result.current.change).toEqual({
      from: { id: "default-profile", name: null },
      to: { id: "p-1", name: "Parent" },
      agents: ["Claude", "Codex"],
    });
    act(() => result.current.cancelChange());
    expect(result.current.change).toBeNull();
    expect(mockSetInUse).not.toHaveBeenCalled();
    await act(async () => {
      await result.current.choose("p-1");
    });
    await act(async () => {
      await result.current.confirmChange();
    });
    expect(result.current.change).toBeNull();
    expect(mockSetInUse).toHaveBeenCalledWith("p-1");
    expect(mockNavigate).toHaveBeenCalledWith({ to: "/accounts" });
  });

  // FE-11 — the AI agents unread: the error shows, and nothing changes.
  it("changes nothing when the AI agents cannot be read", async () => {
    mockAgents.mockRejectedValue(new Error("unreachable"));
    const { result } = renderHook(() => useProfileChip());
    await waitFor(() => expect(result.current.inUse).not.toBeNull());
    await act(async () => {
      await result.current.choose("p-1");
    });
    expect(result.current.error).toEqual({ key: "error.Unknown" });
    expect(mockSetInUse).not.toHaveBeenCalled();
  });

  // F27 — a refused choice is kept as the error to show.
  it("keeps a refused choice as the error to show", async () => {
    mockSetInUse.mockResolvedValue({ status: "error", error: { code: "ProfileNotFound" } });
    const { result } = renderHook(() => useProfileChip());
    await waitFor(() => expect(result.current.inUse).not.toBeNull());
    await act(async () => {
      await result.current.choose("p-1");
    });
    expect(result.current.error).toEqual({ key: "error.ProfileNotFound" });
    expect(mockNavigate).not.toHaveBeenCalled();
  });
});
