import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockInvoke = vi.mocked(invoke);
const gateway = await import("../gateway");

describe("the settings gateway's backup calls (BAK)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // EXP-010, BAK-012 — the folder written into is the one the core's picker gives.
  it("picks a folder, none when the picker is closed", async () => {
    mockInvoke.mockResolvedValueOnce("/media/key").mockResolvedValueOnce(null);
    await expect(gateway.pickExportFolder()).resolves.toBe("/media/key");
    await expect(gateway.pickExportFolder()).resolves.toBeNull();
    expect(mockInvoke).toHaveBeenCalledWith("pick_export_folder");
  });

  // BAK-020 — so is the backup file, its kind named in the window's language.
  it("picks a backup file", async () => {
    mockInvoke.mockResolvedValue("/media/key/a.folioneer");
    await expect(gateway.pickBackupFile("Folioneer backup")).resolves.toBe(
      "/media/key/a.folioneer",
    );
    expect(mockInvoke).toHaveBeenCalledWith("pick_backup_file", { kind: "Folioneer backup" });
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
