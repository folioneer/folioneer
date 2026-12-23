import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockInvoke = vi.mocked(invoke);

// Import after mock is registered so bindings.ts picks up the mock
const {
  shellGateway,
  answerRemovalRequest,
  answerArchivingRequest,
  answerChangeRequest,
  openDemo,
} = await import("./gateway");

describe("shellGateway — getPriceFreshness (MKT-202)", () => {
  beforeEach(() => vi.clearAllMocks());

  it("getPriceFreshness passes through ok result with no args", async () => {
    const freshness = { newest_price_date: "2026-09-15", last_fetch_at: null };
    mockInvoke.mockResolvedValue(freshness);

    const result = await shellGateway.getPriceFreshness();

    expect(result).toEqual({ status: "ok", data: freshness });
    expect(mockInvoke).toHaveBeenCalledWith("get_price_freshness");
  });

  it("getPriceFreshness passes through DatabaseError", async () => {
    mockInvoke.mockRejectedValue({ code: "DatabaseError" });

    const result = await shellGateway.getPriceFreshness();

    expect(result).toEqual({ status: "error", error: { code: "DatabaseError" } });
  });
});

describe("shellGateway — the agent connection (AGT-032, AGT-034, AGT-036)", () => {
  beforeEach(() => vi.clearAllMocks());

  it("getAgentConnectionState returns the state as the core gives it", async () => {
    const state = {
      available: true,
      allowed: true,
      user: "phil",
      requests: [],
      sessions: [],
      removals: [],
    };
    mockInvoke.mockResolvedValue(state);

    expect(await shellGateway.getAgentConnectionState()).toEqual(state);
    expect(mockInvoke).toHaveBeenCalledWith("get_agent_connection_state");
  });

  it("answerAgentConnection sends the request and the answer", async () => {
    mockInvoke.mockResolvedValue(null);

    expect(await shellGateway.answerAgentConnection(4, false)).toEqual({
      status: "ok",
      data: null,
    });
    expect(mockInvoke).toHaveBeenCalledWith("answer_agent_connection", {
      requestId: 4,
      allow: false,
    });
  });

  // AGT-081 — the owner's answer to a removal request; a removal that did nothing comes
  // back with its reason.
  it("answerRemovalRequest sends the request and the answer, and passes its refusal through", async () => {
    mockInvoke.mockResolvedValue(null);
    expect(await answerRemovalRequest(7, true)).toEqual({ status: "ok", data: null });
    expect(mockInvoke).toHaveBeenCalledWith("answer_removal_request", {
      requestId: 7,
      remove: true,
    });

    mockInvoke.mockRejectedValue({ code: "TransactionNotRemoved", reason: "TransactionChanged" });
    expect(await answerRemovalRequest(7, true)).toEqual({
      status: "error",
      error: { code: "TransactionNotRemoved", reason: "TransactionChanged" },
    });
  });

  // AGT-088 — the owner's answer to a change request, and its refusal.
  it("answerChangeRequest sends the request and the answer, and passes its refusal through", async () => {
    mockInvoke.mockResolvedValue(null);
    expect(await answerChangeRequest(8, false)).toEqual({ status: "ok", data: null });
    expect(mockInvoke).toHaveBeenCalledWith("answer_change_request", {
      requestId: 8,
      change: false,
    });

    mockInvoke.mockRejectedValue({ code: "ChangeRequestGone" });
    expect(await answerChangeRequest(8, true)).toEqual({
      status: "error",
      error: { code: "ChangeRequestGone" },
    });
  });

  // AGT-111 — the owner's answer to an archiving request, and its refusal.
  it("answerArchivingRequest sends the request and the answer, and passes its refusal through", async () => {
    mockInvoke.mockResolvedValue(null);
    expect(await answerArchivingRequest(9, false)).toEqual({ status: "ok", data: null });
    expect(mockInvoke).toHaveBeenCalledWith("answer_archiving_request", {
      requestId: 9,
      accept: false,
    });

    mockInvoke.mockRejectedValue({ code: "ArchivingNotDone", reason: "AccountNotEmpty" });
    expect(await answerArchivingRequest(9, true)).toEqual({
      status: "error",
      error: { code: "ArchivingNotDone", reason: "AccountNotEmpty" },
    });
  });

  // AGT-053 — the owner's removal of what a session recorded.
  it("removeAgentRecordings sends the session and returns what was removed", async () => {
    mockInvoke.mockResolvedValue({ removed: 3, kept: 1 });

    expect(await shellGateway.removeAgentRecordings(2)).toEqual({
      status: "ok",
      data: { removed: 3, kept: 1 },
    });
    expect(mockInvoke).toHaveBeenCalledWith("remove_agent_recordings", { sessionId: 2 });
  });

  it("disconnectAgent passes through SessionAlreadyEnded", async () => {
    mockInvoke.mockRejectedValue({ code: "SessionAlreadyEnded" });

    expect(await shellGateway.disconnectAgent(2)).toEqual({
      status: "error",
      error: { code: "SessionAlreadyEnded" },
    });
    expect(mockInvoke).toHaveBeenCalledWith("disconnect_agent", { sessionId: 2 });
  });

  // DEM-011A — the welcome's demo follows this computer's language, which the core is told.
  it("tells the core this computer's language when it asks about the demo", async () => {
    const language = vi.spyOn(navigator, "language", "get").mockReturnValue("en-GB");
    mockInvoke.mockResolvedValue(null);
    await shellGateway.getDemoState();
    expect(mockInvoke).toHaveBeenCalledWith("get_demo_state", { language: "en-GB" });
    await openDemo();
    expect(mockInvoke).toHaveBeenCalledWith("open_demo", { welcomeLanguage: "en-GB" });
    language.mockRestore();
  });
});
