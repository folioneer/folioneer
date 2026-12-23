import { invoke } from "@tauri-apps/api/core";
import { expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

// Import after the mock is registered, so bindings.ts picks it up.
const { profileGateway } = await import("./gateway");

// AGT-100D — the AI agents connected, by the name each gave.
it("names the AI agents connected", async () => {
  vi.mocked(invoke).mockResolvedValue({ sessions: [{ client: "Claude" }, { client: "Codex" }] });
  const agents = await profileGateway.connectedAgents();
  expect(agents).toEqual(["Claude", "Codex"]);
  expect(vi.mocked(invoke)).toHaveBeenCalledWith("get_agent_connection_state");
});
