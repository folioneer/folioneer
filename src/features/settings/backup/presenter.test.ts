import { describe, expect, it } from "vitest";
import type { BackupError, KeptCopy } from "@/bindings";
import {
  agentsDisconnectedMessage,
  backupErrorToI18n,
  backupSavedMessage,
  comparisonRows,
  keptCopyLines,
} from "./presenter";

describe("the backup's presenter (BAK, #508)", () => {
  // BAK-013 — the file written, named without its folder, on either system.
  it("names the file a save wrote", () => {
    for (const written_to of ["/media/key/a.folioneer", "E:\\a.folioneer"]) {
      expect(backupSavedMessage({ written_to })).toEqual({
        key: "settings.backup.saved",
        vars: { name: "a.folioneer" },
      });
    }
  });

  // BAK-022 — the refusal names the newer version when the backup tells it.
  it("names the newer version when it is known", () => {
    expect(backupErrorToI18n({ code: "NewerVersion", version: "0.31.0" })).toEqual({
      key: "settings.backup.failed.newer_version",
      vars: { version: "0.31.0" },
    });
    expect(backupErrorToI18n({ code: "NewerVersion", version: null })).toEqual({
      key: "settings.backup.failed.newer_version_unknown",
    });
  });

  // F27 — every refusal has its own message.
  it.each([
    ["FolderUnavailable", "folder_unavailable"],
    ["WriteFailed", "write_failed"],
    ["Unreadable", "unreadable"],
    ["CopyGone", "copy_gone"],
    ["NotCopied", "not_copied"],
    ["NotPutAside", "not_put_aside"],
    ["NotReplaced", "not_replaced"],
    ["DatabaseError", "database_error"],
  ])("maps %s", (code, key) => {
    expect(backupErrorToI18n({ code } as BackupError)).toEqual({
      key: `settings.backup.failed.${key}`,
    });
  });

  // BAK-030 — a copy says where it comes from, its version when known, and its date.
  it("names a kept copy by its origin, its version and its date", () => {
    const copy: KeptCopy = {
      id: "1",
      origin: "BeforeUpdate",
      app_version: "0.29.0",
      made_at: "2026-12-10T18:02:00",
    };
    const date = "10 décembre 2026 à 18:02";
    expect(keptCopyLines(copy, "fr")).toEqual({
      title: { key: "settings.backup.version", vars: { version: "0.29.0" } },
      detail: { key: "settings.backup.copied_before_update", vars: { date } },
    });
    expect(keptCopyLines({ ...copy, app_version: null }, "fr").title).toEqual({
      key: "settings.backup.version_unknown",
    });
    expect(keptCopyLines({ ...copy, origin: "PutAside" }, "fr")).toEqual({
      title: { key: "settings.backup.put_aside_title" },
      detail: { key: "settings.backup.put_aside_detail", vars: { version: "0.29.0", date } },
    });
    expect(keptCopyLines({ ...copy, origin: "PutAside", app_version: null }, "fr").detail).toEqual({
      key: "settings.backup.put_aside_detail_unknown",
      vars: { date },
    });
  });

  // BAK-020 — the four lines that tell the two portfolios apart.
  it("lines up the two portfolios", () => {
    const inPlace = {
      app_version: "0.30.0",
      accounts: 4,
      transactions: 1231,
      latest_transaction: "2026-12-12",
    };
    const empty = { app_version: null, accounts: 0, transactions: 0, latest_transaction: null };
    expect(comparisonRows(inPlace, empty, "en")).toEqual([
      { id: "version", inPlace: "0.30.0", restored: null },
      { id: "accounts", inPlace: "4", restored: "0" },
      { id: "transactions", inPlace: "1,231", restored: "0" },
      { id: "latest_transaction", inPlace: "December 12, 2026", restored: null },
    ]);
  });

  // BAK-027 — the agents a restore disconnects, told together; nothing when there is none.
  it("tells which agents are disconnected", () => {
    expect(agentsDisconnectedMessage([], "fr")).toBeNull();
    expect(agentsDisconnectedMessage(["Claude Code", "Codex"], "fr")).toEqual({
      key: "settings.backup.restore_dialog.agents",
      vars: { names: "Claude Code et Codex", count: 2 },
    });
  });
});
