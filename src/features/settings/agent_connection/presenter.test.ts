import { describe, expect, it } from "vitest";
import { type AgentClient, connectionSnippet, programPathErrorKey } from "./presenter";

const APPIMAGE = "/home/lea/My apps/Folioneer.AppImage";
const WINDOWS = "C:\\Users\\Lea\\AppData\\Local\\Folioneer\\folioneer.exe";

describe("connectionSnippet", () => {
  // #865 — one command to run, with the program's own path.
  it.each<[AgentClient, string, string]>([
    ["claude_code", APPIMAGE, `claude mcp add --scope user folioneer -- "${APPIMAGE}" --mcp`],
    ["claude_code", WINDOWS, `claude mcp add --scope user folioneer -- "${WINDOWS}" --mcp`],
    ["codex", APPIMAGE, `codex mcp add folioneer -- "${APPIMAGE}" --mcp`],
    ["codex", WINDOWS, `codex mcp add folioneer -- "${WINDOWS}" --mcp`],
  ])("gives %s the command that starts %s", (client, program, command) => {
    expect(connectionSnippet(client, program)).toBe(command);
  });

  it("keeps a path whole that a Unix shell would read", () => {
    expect(connectionSnippet("codex", "/opt/l'a$HOME/b\"c`d\\e!")).toBe(
      "codex mcp add folioneer -- '/opt/l'\\''a$HOME/b\"c`d\\e!' --mcp",
    );
  });

  // #865 — the configuration a client reads back holds the path unchanged.
  it.each<[AgentClient, object]>([
    ["claude_desktop", { command: WINDOWS, args: ["--mcp"] }],
    ["vs_code", { type: "stdio", command: WINDOWS, args: ["--mcp"] }],
    ["other", { command: WINDOWS, args: ["--mcp"] }],
  ])("gives %s a configuration to add", (client, folioneer) => {
    expect(JSON.parse(connectionSnippet(client, WINDOWS))).toEqual({ mcpServers: { folioneer } });
  });
});

describe("programPathErrorKey", () => {
  it("names the refusal's own text", () => {
    expect(programPathErrorKey({ code: "ProgramPathUnknown" })).toBe("error.ProgramPathUnknown");
  });
});
