import { fireEvent, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { RestoreComparison } from "@/bindings";
import type { useBackupSection } from "./useBackupSection";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));
vi.mock("@/lib/logger", () => ({ logger: { info: vi.fn() } }));
let state: ReturnType<typeof useBackupSection>;
vi.mock("./useBackupSection", () => ({ useBackupSection: () => state }));

const { BackupSection } = await import("./BackupSection");

const element = (id: string) => document.getElementById(id);
const click = (id: string) => fireEvent.click(element(id) as HTMLElement);
const summary = { app_version: null, accounts: 3, transactions: 2, latest_transaction: null };
const comparison: RestoreComparison = {
  in_place: summary,
  restored: summary,
  puts_aside: true,
  connected_agents: ["Claude Code"],
};

describe("BackupSection (#508, the validated mock)", () => {
  beforeEach(() => {
    state = {
      copies: [],
      work: null,
      outcome: null,
      asked: null,
      demoOpen: false,
      save: vi.fn(),
      askRestoreFile: vi.fn(),
      askRestoreCopy: vi.fn(),
      cancelRestore: vi.fn(),
      confirmRestore: vi.fn(),
    };
  });

  it("offers to save and to restore, with no list while no copy is kept", () => {
    render(<BackupSection />);
    click("settings-save-backup");
    click("settings-restore-file");
    expect(state.save).toHaveBeenCalledTimes(1);
    expect(state.askRestoreFile).toHaveBeenCalledTimes(1);
    expect(element("settings-kept-copies")).toBeNull();
    expect(element("restore-dialog")).toBeNull();
  });

  // BAK-030 — each kept copy is restored from its row.
  it("restores a kept copy from its row", () => {
    state.copies = ["a", "b"].map((id) => ({
      id,
      origin: "BeforeUpdate" as const,
      app_version: null,
      made_at: "2026-12-10T18:02:00Z",
    }));
    render(<BackupSection />);
    click("settings-restore-copy-1");
    expect(state.askRestoreCopy).toHaveBeenCalledWith("b");
  });

  // DEM-016, DEM-022 — in the demo the copies are listed and nothing acts.
  it("acts on nothing while the demo is open", () => {
    state.demoOpen = true;
    state.copies = [
      { id: "a", origin: "PutAside", app_version: "0.29.0", made_at: "2026-12-10T18:02:00Z" },
    ];
    render(<BackupSection />);
    for (const id of ["settings-save-backup", "settings-restore-file", "settings-restore-copy-0"]) {
      expect(element(id)).toBeDisabled();
    }
    expect(element("settings-backup-demo")).not.toBeNull();
  });

  it.each([
    ["done", "status"],
    ["failed", "alert"],
  ] as const)("announces what was %s", (kind, role) => {
    state.outcome = { kind, message: { key: "what.happened" } };
    render(<BackupSection />);
    expect(element("settings-backup-outcome")).toHaveAttribute("role", role);
    expect(element("settings-backup-outcome")).toHaveTextContent("what.happened");
  });

  // BAK-020, BAK-027 — the comparison, what is put aside and the agents, then the answer.
  it("compares the two portfolios and waits for the answer", () => {
    state.asked = { source: { kind: "KeptCopy", id: "a" }, comparison };
    render(<BackupSection />);
    expect(document.querySelectorAll("#restore-dialog tbody tr")).toHaveLength(4);
    expect(element("restore-row-version")).toHaveTextContent("version_unknown");
    expect(element("restore-put-aside")).not.toBeNull();
    expect(element("restore-agents")).not.toBeNull();
    click("restore-cancel");
    expect(state.cancelRestore).toHaveBeenCalledTimes(1);
    click("restore-confirm");
    expect(state.confirmRestore).toHaveBeenCalledTimes(1);
  });

  // BAK-023 — an empty portfolio is not put aside: the dialog does not say it is.
  it("promises no way back to an empty portfolio", () => {
    const asked = { ...comparison, puts_aside: false, connected_agents: [] };
    state.asked = { source: { kind: "KeptCopy", id: "a" }, comparison: asked };
    state.work = "restoring";
    render(<BackupSection />);
    expect(element("restore-put-aside")).toBeNull();
    expect(element("restore-agents")).toBeNull();
    expect(element("restore-confirm")).toBeDisabled();
    expect(element("restore-cancel")).toBeDisabled();
  });
});
