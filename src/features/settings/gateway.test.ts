import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ScheduledFetchRun, ScheduledFetchStatus } from "@/bindings";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockInvoke = vi.mocked(invoke);

// Import after mock is registered so bindings.ts picks up the mock
const { settingsGateway, ...providerGateway } = await import("./gateway");

// ---------------------------------------------------------------------------
// configureScheduledFetch
// ---------------------------------------------------------------------------

describe("settingsGateway — configureScheduledFetch", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // SPF-012 — ok pass-through
  it("configureScheduledFetch passes through ok result (SPF-012)", async () => {
    mockInvoke.mockResolvedValue(null);

    const result = await settingsGateway.configureScheduledFetch(true, "19:00");

    expect(result).toEqual({ status: "ok", data: null });
    expect(mockInvoke).toHaveBeenCalledWith("configure_scheduled_fetch", {
      enabled: true,
      triggerTime: "19:00",
    });
  });

  // SPF-019 — malformed trigger time rejected
  it("configureScheduledFetch passes through InvalidTriggerTime error (SPF-019)", async () => {
    mockInvoke.mockRejectedValue({ code: "InvalidTriggerTime" });

    const result = await settingsGateway.configureScheduledFetch(true, "25:99");

    expect(result).toEqual({ status: "error", error: { code: "InvalidTriggerTime" } });
  });

  // SPF-013 — OS schedule registration failure
  it("configureScheduledFetch passes through ScheduleRegistrationFailed error (SPF-013)", async () => {
    mockInvoke.mockRejectedValue({ code: "ScheduleRegistrationFailed" });

    const result = await settingsGateway.configureScheduledFetch(true, "19:00");

    expect(result).toEqual({ status: "error", error: { code: "ScheduleRegistrationFailed" } });
  });

  // SPF-013 — OS schedule removal failure (disabling)
  it("configureScheduledFetch passes through ScheduleRemovalFailed error (SPF-013)", async () => {
    mockInvoke.mockRejectedValue({ code: "ScheduleRemovalFailed" });

    const result = await settingsGateway.configureScheduledFetch(false, "19:00");

    expect(result).toEqual({ status: "error", error: { code: "ScheduleRemovalFailed" } });
  });

  // infrastructure failure
  it("configureScheduledFetch passes through DatabaseError", async () => {
    mockInvoke.mockRejectedValue({ code: "DatabaseError" });

    const result = await settingsGateway.configureScheduledFetch(true, "19:00");

    expect(result).toEqual({ status: "error", error: { code: "DatabaseError" } });
  });
});

// ---------------------------------------------------------------------------
// getScheduledFetchStatus
// ---------------------------------------------------------------------------

describe("settingsGateway — getScheduledFetchStatus", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // SPF-052 — ok pass-through, fresh install (no run yet)
  it("getScheduledFetchStatus passes through ok result with no last run (SPF-052)", async () => {
    const status: ScheduledFetchStatus = {
      configuration: { enabled: false, trigger_time: "22:15" },
      last_run: null,
    };
    mockInvoke.mockResolvedValue(status);

    const result = await settingsGateway.getScheduledFetchStatus();

    expect(result).toEqual({ status: "ok", data: status });
    expect(mockInvoke).toHaveBeenCalledWith("get_scheduled_fetch_status");
  });

  // SPF-052 — ok pass-through with a completed run
  it("getScheduledFetchStatus passes through ok result with a completed run", async () => {
    const run: ScheduledFetchRun = {
      executed_at: "2026-07-12T19:00:00Z",
      trigger_date: "2026-07-12",
      outcome: "Succeeded",
      updated_count: 12,
      skipped_count: 2,
    };
    const status: ScheduledFetchStatus = {
      configuration: { enabled: true, trigger_time: "19:00" },
      last_run: run,
    };
    mockInvoke.mockResolvedValue(status);

    const result = await settingsGateway.getScheduledFetchStatus();

    expect(result).toEqual({ status: "ok", data: status });
  });

  // infrastructure failure
  it("getScheduledFetchStatus passes through DatabaseError", async () => {
    mockInvoke.mockRejectedValue({ code: "DatabaseError" });

    const result = await settingsGateway.getScheduledFetchStatus();

    expect(result).toEqual({ status: "error", error: { code: "DatabaseError" } });
  });
});

describe("settingsGateway — the agent connection setting (AGT-022, AGT-023)", () => {
  beforeEach(() => vi.clearAllMocks());

  const state = {
    available: true,
    allowed: true,
    user: "phil",
    requests: [],
    sessions: [],
    removals: [],
  };

  it("getAgentConnectionState returns the state as the core gives it", async () => {
    mockInvoke.mockResolvedValue(state);

    expect(await settingsGateway.getAgentConnectionState()).toEqual(state);
    expect(mockInvoke).toHaveBeenCalledWith("get_agent_connection_state");
  });

  it("setAgentsAllowed sends the switch and returns the new state", async () => {
    mockInvoke.mockResolvedValue(state);

    expect(await settingsGateway.setAgentsAllowed(true)).toEqual({ status: "ok", data: state });
    expect(mockInvoke).toHaveBeenCalledWith("set_agents_allowed", { allowed: true });
  });

  it("getAgentProgram returns the program as the core gives it", async () => {
    const program = { path: "/usr/bin/folioneer", claude_desktop_file: null };
    mockInvoke.mockResolvedValue(program);

    expect(await settingsGateway.getAgentProgram()).toEqual({
      status: "ok",
      data: program,
    });
    expect(mockInvoke).toHaveBeenCalledWith("get_agent_program");
  });

  it("setAgentsAllowed passes through NoAgentChannel", async () => {
    mockInvoke.mockRejectedValue({ code: "NoAgentChannel" });

    expect(await settingsGateway.setAgentsAllowed(true)).toEqual({
      status: "error",
      error: { code: "NoAgentChannel" },
    });
  });
});

describe("price provider commands (MKT-214, MKT-215)", () => {
  beforeEach(() => vi.clearAllMocks());

  it("reads and passes the choice through", async () => {
    const choice = { chosen: null, offered: ["yahoo_finance"] };
    vi.mocked(invoke).mockResolvedValue(choice);

    await expect(providerGateway.getPriceProviderChoice()).resolves.toEqual(choice);
    await expect(providerGateway.setPriceProviderChoice("yahoo_finance")).resolves.toEqual({
      status: "ok",
      data: choice,
    });
    expect(invoke).toHaveBeenCalledWith("set_price_provider_choice", { chosen: "yahoo_finance" });
  });

  it("starts the first fetch as the launch does, and passes a refusal through", async () => {
    vi.mocked(invoke).mockRejectedValue({ code: "NoExternalProvider" });

    await expect(providerGateway.fetchAllAssetPrices()).resolves.toEqual({
      status: "error",
      error: { code: "NoExternalProvider" },
    });
    expect(invoke).toHaveBeenCalledWith("fetch_all_asset_prices", { trigger: "Launch" });
  });
});

// DEM-011 — Settings opens the demo of the portfolio's country, whatever the computer's language.
describe("openDemo", () => {
  it("asks for the country's demo", async () => {
    vi.mocked(invoke).mockResolvedValue(null);
    await providerGateway.openDemo();
    expect(invoke).toHaveBeenCalledWith("open_demo", { welcomeLanguage: null });
  });
});
