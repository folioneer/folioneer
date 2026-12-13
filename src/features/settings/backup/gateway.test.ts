import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

const mockInvoke = vi.mocked(invoke);
const gateway = await import("../gateway");

describe("the settings gateway's backup calls (BAK)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // BAK-012 — the picker offers the backup files.
  it("picks a backup file by its extension", async () => {
    vi.mocked(open).mockResolvedValue("/media/key/a.folioneer");
    await expect(gateway.pickBackupFile("Folioneer backup")).resolves.toBe(
      "/media/key/a.folioneer",
    );
    expect(open).toHaveBeenCalledWith({
      directory: false,
      multiple: false,
      filters: [{ name: "Folioneer backup", extensions: ["folioneer"] }],
    });
  });

  const source = { kind: "KeptCopy", id: "update/one" } as const;
  it.each([
    ["save_backup", () => gateway.saveBackup("/media/key"), { folder: "/media/key" }],
    ["compare_restore", () => gateway.compareRestore(source), { source }],
    ["restore_portfolio", () => gateway.restorePortfolio(source), { source }],
  ])("%s passes its arguments and its refusal through", async (command, call, args) => {
    mockInvoke.mockRejectedValue({ code: "Unreadable" });
    await expect(call()).resolves.toEqual({ status: "error", error: { code: "Unreadable" } });
    expect(mockInvoke).toHaveBeenCalledWith(command, args);
  });

  it("get_kept_copies returns the list", async () => {
    mockInvoke.mockResolvedValue([]);
    await expect(gateway.getKeptCopies()).resolves.toEqual({ status: "ok", data: [] });
  });
});
