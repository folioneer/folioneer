import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { KeptCopy, RestoreComparison } from "@/bindings";

const navigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => navigate }));
const translate = vi.hoisted(() => (key: string) => key);
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: translate }) }));
vi.mock("@/lib/logger", () => ({
  logger: { info: vi.fn(), warn: vi.fn(), error: vi.fn() },
}));
const fetchFirstSteps = vi.hoisted(() => vi.fn());
vi.mock("@/lib/store", () => ({
  selectDemoOpen: () => false,
  useAppStore: (select: (state: unknown) => unknown) => select({ fetchFirstSteps }),
}));
vi.mock("../gateway", () => ({
  compareRestore: vi.fn(),
  getKeptCopies: vi.fn(),
  pickBackupFile: vi.fn(),
  pickExportFolder: vi.fn(),
  restorePortfolio: vi.fn(),
  saveBackup: vi.fn(),
}));

const gateway = vi.mocked(await import("../gateway"));
const { useBackupSection } = await import("./useBackupSection");

const copy: KeptCopy = {
  id: "put-aside/one",
  origin: "PutAside",
  app_version: "0.29.0",
  made_at: "2026-12-10T18:02:00Z",
};
const summary = { app_version: "0.29.0", accounts: 3, transactions: 2, latest_transaction: null };
const comparison: RestoreComparison = {
  in_place: summary,
  restored: summary,
  puts_aside: true,
  connected_agents: [],
};

async function mounted() {
  const hook = renderHook(() => useBackupSection());
  await waitFor(() => expect(gateway.getKeptCopies).toHaveBeenCalled());
  return hook.result;
}

describe("useBackupSection (BAK, #508)", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    gateway.getKeptCopies.mockResolvedValue({ status: "ok", data: [copy] });
    gateway.compareRestore.mockResolvedValue({ status: "ok", data: comparison });
  });

  // BAK-030 — the kept copies are listed; a list that cannot be read says so.
  it("lists the kept copies", async () => {
    const result = await mounted();
    await waitFor(() => expect(result.current.copies).toEqual([copy]));
  });

  it.each([
    ["is refused", () => Promise.resolve({ status: "error", error: { code: "DatabaseError" } })],
    ["throws", () => Promise.reject(new Error("bridge gone"))],
  ])("says the copies could not be read when the list %s", async (_, answer) => {
    gateway.getKeptCopies.mockImplementation(answer as typeof gateway.getKeptCopies);
    const result = await mounted();
    await waitFor(() =>
      expect(result.current.outcome?.message.key).toBe("settings.backup.failed.copies_unreadable"),
    );
  });

  // BAK-013, FST-014 — saved: the file is named and the first steps are read again.
  it("saves where the user chose", async () => {
    gateway.pickExportFolder.mockResolvedValue("/media/key");
    gateway.saveBackup.mockResolvedValue({
      status: "ok",
      data: { written_to: "/media/key/a.folioneer" },
    });
    const result = await mounted();
    await act(() => result.current.save());
    expect(gateway.saveBackup).toHaveBeenCalledWith("/media/key");
    expect(result.current.outcome).toEqual({
      kind: "done",
      message: { key: "settings.backup.saved", vars: { name: "a.folioneer" } },
    });
    expect(fetchFirstSteps).toHaveBeenCalledTimes(1);
    expect(result.current.work).toBeNull();
  });

  // Closing a picker does nothing.
  it("does nothing when a picker is closed", async () => {
    gateway.pickExportFolder.mockResolvedValue(null);
    gateway.pickBackupFile.mockResolvedValue(null);
    const result = await mounted();
    await act(() => result.current.save());
    await act(() => result.current.askRestoreFile());
    expect(gateway.saveBackup).not.toHaveBeenCalled();
    expect(gateway.compareRestore).not.toHaveBeenCalled();
    expect(result.current.outcome).toBeNull();
  });

  // BAK-S13 — a save refused, or whose call throws, says that nothing was saved.
  it("says nothing was saved when the save fails", async () => {
    gateway.pickExportFolder.mockResolvedValue("/media/key");
    gateway.saveBackup.mockResolvedValueOnce({
      status: "error",
      error: { code: "FolderUnavailable" },
    });
    const result = await mounted();
    await act(() => result.current.save());
    expect(result.current.outcome?.message.key).toBe("settings.backup.failed.folder_unavailable");
    gateway.saveBackup.mockRejectedValueOnce(new Error("bridge gone"));
    await act(() => result.current.save());
    expect(result.current.outcome?.message.key).toBe("settings.backup.failed.write_failed");
    expect(result.current.work).toBeNull();
    expect(fetchFirstSteps).not.toHaveBeenCalled();
  });

  // BAK-020 — a file is compared first; BAK-S16 — given up, nothing is restored.
  it("asks before restoring a file, and restores nothing when given up", async () => {
    gateway.pickBackupFile.mockResolvedValue("/media/key/a.folioneer");
    const result = await mounted();
    await act(() => result.current.askRestoreFile());
    const source = { kind: "File", path: "/media/key/a.folioneer" };
    expect(result.current.asked).toEqual({ source, comparison });
    act(() => result.current.cancelRestore());
    expect(result.current.asked).toBeNull();
    expect(gateway.restorePortfolio).not.toHaveBeenCalled();
  });

  // BAK-022 — what cannot be restored is refused before anything is asked.
  it("says why a file is refused, and asks nothing", async () => {
    gateway.pickBackupFile.mockResolvedValue("/media/key/a.folioneer");
    gateway.compareRestore.mockResolvedValue({ status: "error", error: { code: "Unreadable" } });
    const result = await mounted();
    await act(() => result.current.askRestoreFile());
    expect(result.current.asked).toBeNull();
    expect(result.current.outcome?.message.key).toBe("settings.backup.failed.unreadable");
  });

  // BAK-023, BAK-026 — confirmed: restored, the list read again, the accounts page behind.
  it.each([
    [true, "settings.backup.restored_put_aside"],
    [false, "settings.backup.restored"],
  ])("restores a kept copy once confirmed (put aside: %s)", async (put_aside, key) => {
    gateway.restorePortfolio.mockResolvedValue({ status: "ok", data: { put_aside } });
    const result = await mounted();
    await act(() => result.current.confirmRestore());
    expect(gateway.restorePortfolio).not.toHaveBeenCalled();

    await act(() => result.current.askRestoreCopy(copy.id));
    await act(() => result.current.confirmRestore());
    expect(gateway.restorePortfolio).toHaveBeenCalledWith({ kind: "KeptCopy", id: copy.id });
    expect(result.current.outcome).toEqual({ kind: "done", message: { key } });
    expect(result.current.asked).toBeNull();
    expect(gateway.getKeptCopies).toHaveBeenCalledTimes(2);
    expect(navigate).toHaveBeenCalledWith({ to: "/accounts" });
  });

  // BAK-024 — restored, though the list cannot be read again after.
  it("still says the portfolio is restored when the list cannot be read again", async () => {
    gateway.restorePortfolio.mockResolvedValue({ status: "ok", data: { put_aside: true } });
    const result = await mounted();
    await act(() => result.current.askRestoreCopy(copy.id));
    gateway.getKeptCopies.mockRejectedValueOnce(new Error("bridge gone"));
    await act(() => result.current.confirmRestore());
    expect(result.current.outcome?.message.key).toBe("settings.backup.restored_put_aside");
  });

  // BAK-S6 — a restore refused: nothing changed, and the page stays.
  it("says nothing changed when the restore fails", async () => {
    gateway.restorePortfolio.mockResolvedValue({
      status: "error",
      error: { code: "NotPutAside" },
    });
    const result = await mounted();
    await act(() => result.current.askRestoreCopy(copy.id));
    await act(() => result.current.confirmRestore());
    expect(result.current.outcome?.message.key).toBe("settings.backup.failed.not_put_aside");
    expect(result.current.asked).toBeNull();
    expect(navigate).not.toHaveBeenCalled();
  });
});
