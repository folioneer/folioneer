import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn((_command: string, _args: unknown) => Promise.resolve()));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const { logger } = await import("./logger");

describe("logger — the text and its values leave apart (REP-020)", () => {
  beforeEach(() => {
    invoke.mockClear();
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  it("sends the text alone when there is no value", () => {
    logger.error("[Page] failed");
    expect(invoke).toHaveBeenCalledWith("log_frontend", {
      level: "error",
      message: "[Page] failed",
      values: null,
    });
  });

  it("sends the values as JSON, an error by its kind and its sentence", () => {
    logger.error("[Page] failed", { name: "PEA Phil", err: new TypeError("no PEA Phil") });
    expect(invoke).toHaveBeenCalledWith("log_frontend", {
      level: "error",
      message: "[Page] failed",
      values: JSON.stringify([
        { name: "PEA Phil", err: { error: "TypeError", message: "no PEA Phil" } },
      ]),
    });
  });

  it("still logs a value that cannot be written", () => {
    const loop: Record<string, unknown> = {};
    loop.self = loop;
    logger.error("[Page] failed", loop);
    expect(invoke.mock.calls[0]?.[1]).toMatchObject({
      values: '"[Circular or Non-Serializable Object]"',
    });
  });
});
