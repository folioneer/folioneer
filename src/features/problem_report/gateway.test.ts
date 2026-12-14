import { describe, expect, it, vi } from "vitest";

const commands = vi.hoisted(() => ({
  getProblemReport: vi.fn(),
  getProblemReportMessage: vi.fn(),
  sendProblemReport: vi.fn(),
  openGuide: vi.fn(),
}));
vi.mock("@/bindings", () => ({ commands }));

const { problemReportGateway } = await import("./gateway");

const request = { text: "text", masked: true, as_of: null, without_log: "no log" };

describe("problemReportGateway", () => {
  it.each([
    ["read", commands.getProblemReport, [request]],
    ["message", commands.getProblemReportMessage, [request]],
    ["send", commands.sendProblemReport, [request, "Gmail"]],
    ["openGuide", commands.openGuide, [true]],
  ] as const)("%s passes the request and the answer through", async (name, command, args) => {
    const answer = { status: "error", error: { code: "EmptyText" } };
    command.mockResolvedValueOnce(answer);
    expect(await (problemReportGateway[name] as (...sent: unknown[]) => unknown)(...args)).toBe(
      answer,
    );
    expect(command).toHaveBeenCalledWith(...args);
  });
});
