import type { AgentConnectionError } from "@/bindings";

/** The AI agent clients the settings say how to connect (#865), in the order shown. */
export const AGENT_CLIENTS = [
  "claude_code",
  "claude_desktop",
  "codex",
  "vs_code",
  "other",
] as const;

export type AgentClient = (typeof AGENT_CLIENTS)[number];

/**
 * `path` as one word of a terminal command. Double quotes do for every terminal; a Unix path
 * holding a character a shell still reads inside them is put in single quotes. A Windows path
 * keeps its double quotes, the only ones its two terminals share.
 */
function quoted(path: string): string {
  const readByAShell = path.startsWith("/") && /[\\"$`!]/.test(path);
  return readByAShell ? `'${path.replaceAll("'", "'\\''")}'` : `"${path}"`;
}

function configuration(program: string, type?: "stdio"): string {
  const folioneer = { ...(type && { type }), command: program, args: ["--mcp"] };
  return JSON.stringify({ mcpServers: { folioneer } }, null, 2);
}

/** #865 — what the user copies so that `client` starts `program` with `--mcp`. */
export function connectionSnippet(client: AgentClient, program: string): string {
  switch (client) {
    case "claude_code":
      return `claude mcp add --scope user folioneer -- ${quoted(program)} --mcp`;
    case "codex":
      return `codex mcp add folioneer -- ${quoted(program)} --mcp`;
    case "vs_code":
      return configuration(program, "stdio");
    case "claude_desktop":
    case "other":
      return configuration(program);
  }
}

/** The text saying why the program's path cannot be told. */
export function programPathErrorKey(error: AgentConnectionError): string {
  return `error.${error.code}`;
}
