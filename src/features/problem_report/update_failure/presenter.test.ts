import { describe, expect, it } from "vitest";
import i18n from "@/i18n/config";
import { ofRestore, ofStart, ofUpdate, type ReportedUpdate, reportedRows } from "./presenter";

/** What the report says, in English. */
const said = (update: ReportedUpdate) =>
  reportedRows(update).map(({ label, value }) => {
    const say = (it: typeof value) =>
      typeof it === "string" ? it : i18n.t(it.key, { ...it.vars, lng: "en" });
    return `${say(label)}: ${say(value)}`;
  });

describe("reportedRows (REP-018)", () => {
  it("tells the update's failure, then the return's", () => {
    const failure = {
      kind: "PutBack",
      running: "0.31.0",
      version: "0.30.0",
      error: "MigrationFailed",
      detail: "migration 45 failed",
      backups_dir: "/data/backups",
    } as const;

    expect(said(ofStart(failure, "DownloadFailed"))).toEqual([
      "Update: from 0.30.0 to 0.31.0",
      "Failed step: update of the portfolio",
      "Error: MigrationFailed",
      "Portfolio put back: yes",
      "Installation of version 0.30.0: failed (DownloadFailed)",
    ]);
    expect(said(ofStart({ ...failure, version: null }, "VersionUnknown"))).toEqual([
      "Version: 0.31.0",
      "Failed step: update of the portfolio",
      "Error: MigrationFailed",
      "Portfolio put back: yes",
      "Installation of the other version: failed (VersionUnknown)",
    ]);
  });

  it.each([
    ["Copy", "copy of the portfolio", "Portfolio: as it was"],
    ["Migration", "update of the portfolio", "Portfolio put back: no"],
    ["Opening", "opening of the portfolio", "Portfolio: as it was"],
  ] as const)("tells a start stopped at %s", (step, named, portfolio) => {
    const failure = {
      kind: "NotOpened",
      running: "0.31.0",
      version: "0.31.0",
      step,
      error: "StorageFull",
      detail: "disk full",
    } as const;

    expect(said(ofStart(failure))).toEqual([
      "Version: 0.31.0",
      `Failed step: ${named}`,
      "Error: StorageFull",
      portfolio,
    ]);
  });

  it("does not say what became of a portfolio its migrations may have changed", () => {
    const failure = {
      kind: "NotOpened",
      running: "0.31.0",
      version: "0.30.0",
      step: "Opening",
      error: "DatabaseError 14",
      detail: "unable to open",
    } as const;

    expect(said(ofStart(failure))).toEqual([
      "Update: from 0.30.0 to 0.31.0",
      "Failed step: opening of the portfolio",
      "Error: DatabaseError 14",
    ]);
  });

  it("tells that the user went back, before and after the restore", () => {
    expect(said(ofStart({ kind: "TooRecent", running: "0.30.0", version: "0.31.0" }))).toEqual([
      "Went back: from 0.31.0 to 0.30.0",
      "Portfolio: as it was",
    ]);
    const restored = {
      copied_at: null,
      left_by: null,
      version_left: null,
      version_reached: "0.30.0",
    };
    expect(said(ofRestore(restored))).toEqual(["Went back: to 0.30.0", "Portfolio: restored"]);
  });

  it.each([
    ["Download", "download"],
    ["Installation", "installation"],
  ] as const)("tells a %s that failed while the portfolio was open (REP-S13)", (step, named) => {
    expect(said(ofUpdate("0.30.0", "0.31.0", step, "OperationFailed"))).toEqual([
      "Update: from 0.30.0 to 0.31.0",
      `Failed step: ${named}`,
      "Error: OperationFailed",
      "Portfolio: as it was",
    ]);
  });
});
