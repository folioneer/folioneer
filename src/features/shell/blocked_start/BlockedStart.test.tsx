import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  getOfferedCopy: vi.fn(),
  readRestoreAtStart: vi.fn(),
  restoreAtStart: vi.fn(),
  installLastVersion: vi.fn(() => new Promise(() => {})),
  onVersionProgress: vi.fn(() => Promise.resolve(() => {})),
  openDownloadPage: vi.fn(),
}));
vi.mock("@/features/settings/gateway", () => ({ pickBackupFile: vi.fn() }));
vi.mock("@/features/problem_report/report_dialog/ProblemReportDialog", () => ({
  ProblemReportDialog: ({ update }: { update: unknown }) => (
    <div id="report">{JSON.stringify(update)}</div>
  ),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, unknown>) =>
      vars && Object.keys(vars).length > 0 ? `${key}:${JSON.stringify(vars)}` : key,
    i18n: { language: "en" },
  }),
}));

import type { BackupSummary, OfferedCopy, StartFailure } from "@/bindings";
import { pickBackupFile } from "@/features/settings/gateway";
import * as gateway from "../gateway";
import { BlockedStart } from "./BlockedStart";

const HOLDS: BackupSummary = {
  app_version: "0.30.0",
  accounts: 4,
  transactions: 214,
  latest_transaction: "2027-01-08",
};
const OFFERED: OfferedCopy = {
  copy: {
    id: "update/portfolio-0.30.0",
    origin: "BeforeUpdate",
    app_version: "0.30.0",
    made_at: "2027-01-12T08:14:00Z",
  },
  holds: HOLDS,
};
const TOO_RECENT: StartFailure = { kind: "TooRecent", running: "0.30.0", version: "0.31.0" };

const byId = (id: string) => document.getElementById(id);
const click = async (id: string) => {
  await act(async () => {
    fireEvent.click(byId(id) as HTMLElement);
  });
};
const reported = () => JSON.parse(byId("report")?.textContent ?? "null");
async function open(failure: StartFailure, offered: OfferedCopy | null = OFFERED) {
  vi.mocked(gateway.getOfferedCopy).mockResolvedValue({ status: "ok", data: offered });
  await act(async () => {
    render(<BlockedStart failure={failure} />);
  });
}

describe("BlockedStart", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // UPD-048 — any other reason, the error closed at first.
  it("says the portfolio could not be opened", async () => {
    await open({
      kind: "NotOpened",
      running: "0.31.0",
      version: "0.30.0",
      step: "Copy",
      error: "StorageFull",
      detail: "disk full",
    });

    expect(byId("blocked-start-message")).toHaveTextContent("blocked_start.not_opened");
    expect(byId("blocked-start-detail")).not.toBeVisible();
    await click("blocked-start-details");
    expect(byId("blocked-start-detail")).toBeVisible();
    expect(byId("blocked-start-detail")).toHaveTextContent("disk full");
    expect(gateway.getOfferedCopy).not.toHaveBeenCalled();
  });

  it("reports a portfolio that does not open (REP-S15)", async () => {
    await open({
      kind: "NotOpened",
      running: "0.31.0",
      version: null,
      step: "Opening",
      error: "DatabaseError 26",
      detail: "file is not a database",
    });
    await click("blocked-start-report");
    expect(reported()).toEqual({
      from: null,
      to: "0.31.0",
      failure: { step: "Opening", error: "DatabaseError 26" },
      portfolio: "untouched",
      since: null,
    });
  });

  it("reports a start on a portfolio too recent (REP-015)", async () => {
    await open(TOO_RECENT);
    await click("blocked-start-report");
    expect(reported()).toMatchObject({ from: "0.31.0", to: "0.30.0", failure: null });
  });

  // UPD-040, UPD-041 — the newer version is named, and what the copy offered holds is shown.
  it("offers the copy the running version left", async () => {
    await open(TOO_RECENT);

    const message = byId("blocked-start-message");
    expect(message).toHaveTextContent('"version":"0.31.0"');
    expect(message).toHaveTextContent("blocked_start.own_copy");
    expect(byId("blocked-start-accounts")).toHaveTextContent("4");
    expect(byId("blocked-start-transactions")).toHaveTextContent("214");
    expect(byId("blocked-start-latest_transaction")).toHaveTextContent("January 8, 2027");
    expect(byId("blocked-start-copied_at")).toHaveTextContent("January 12, 2027");
  });

  // UPD-041 — another version's copy is not said to be this one's.
  it("does not claim another version's copy", async () => {
    await open(TOO_RECENT, { ...OFFERED, copy: { ...OFFERED.copy, app_version: "0.29.0" } });
    expect(byId("blocked-start-message")).toHaveTextContent("blocked_start.other_copy");
  });

  // UPD-040 — versions that are not known have their own words.
  it("says a version that is not known without a name", async () => {
    await open(
      { ...TOO_RECENT, version: null },
      { ...OFFERED, copy: { ...OFFERED.copy, app_version: null } },
    );
    expect(byId("blocked-start-message")).toHaveTextContent("blocked_start.too_recent_unknown");
    expect(byId("blocked-start-copy-title")).toHaveTextContent("blocked_start.copy_title_unknown");
    await click("blocked-start-restore-copy");
    expect(screen.getByText(/confirm_put_aside_unknown/)).toBeVisible();
    expect(screen.queryByText(/confirm_not_offered/)).toBeNull();
  });

  // BAK-029 — nothing is restored before the confirmation; then the dialog waits for the restart.
  it("restores the copy once confirmed", async () => {
    vi.mocked(gateway.restoreAtStart).mockResolvedValue({ status: "ok", data: null });
    await open(TOO_RECENT);

    await click("blocked-start-restore-copy");
    await click("blocked-start-cancel");
    expect(gateway.restoreAtStart).not.toHaveBeenCalled();

    await click("blocked-start-restore-copy");
    await click("blocked-start-restore");
    expect(gateway.restoreAtStart).toHaveBeenCalledWith({
      kind: "KeptCopy",
      id: "update/portfolio-0.30.0",
    });
    expect(byId("blocked-start-restore")).toBeDisabled();
  });

  // BAK-024 — a restore refused says why, and can be asked again.
  it.each([
    ["refused", () => Promise.resolve({ status: "error", error: { code: "NotPutAside" } })],
    ["thrown", () => Promise.reject(new Error("gone"))],
  ])("says why a restore did not happen: %s", async (how, answer) => {
    vi.mocked(gateway.restoreAtStart).mockImplementation(answer as never);
    await open(TOO_RECENT);
    await click("blocked-start-restore-copy");
    await click("blocked-start-restore");

    expect(screen.getByRole("alert")).toHaveTextContent(
      how === "refused"
        ? "settings.backup.failed.not_put_aside"
        : "settings.backup.failed.not_replaced",
    );
    expect(byId("blocked-start-restore")).toBeNull();
    expect(byId("blocked-start-restore-copy")).toBeEnabled();
  });

  // UPD-041, BAK-029 — without a copy, a backup file is summed up, then restored.
  it("restores a backup file when no copy can be read", async () => {
    vi.mocked(pickBackupFile).mockResolvedValue("/usb/old.folioneer");
    vi.mocked(gateway.readRestoreAtStart).mockResolvedValue({ status: "ok", data: HOLDS });
    vi.mocked(gateway.restoreAtStart).mockResolvedValue({ status: "ok", data: null });
    await open(TOO_RECENT, null);

    expect(byId("blocked-start-no-copy")).toBeVisible();
    expect(byId("blocked-start-restore-copy")).toBeNull();
    await click("blocked-start-restore-file");
    expect(byId("blocked-start-transactions")).toHaveTextContent("214");
    expect(byId("blocked-start-copied_at")).toBeNull();
    await click("blocked-start-restore");
    expect(gateway.restoreAtStart).toHaveBeenCalledWith({
      kind: "File",
      path: "/usb/old.folioneer",
    });
  });

  it("asks nothing when the picker is closed or the file is refused", async () => {
    vi.mocked(pickBackupFile).mockResolvedValueOnce(null).mockResolvedValue("/usb/note.folioneer");
    vi.mocked(gateway.readRestoreAtStart).mockResolvedValue({
      status: "error",
      error: { code: "Unreadable" },
    });
    await open(TOO_RECENT);

    await click("blocked-start-restore-file");
    expect(gateway.readRestoreAtStart).not.toHaveBeenCalled();
    await click("blocked-start-restore-file");
    expect(screen.getByRole("alert")).toHaveTextContent("settings.backup.failed.unreadable");
    expect(byId("blocked-start-restore")).toBeNull();
  });

  // BAK-034 — no room to read the copy: the copies are not said to be unreadable.
  it("says so when this computer has no room to read the copy", async () => {
    vi.mocked(gateway.getOfferedCopy).mockResolvedValue({
      status: "error",
      error: { code: "NotCopied" },
    });
    await act(async () => {
      render(<BlockedStart failure={TOO_RECENT} />);
    });
    expect(screen.getByRole("alert")).toHaveTextContent("settings.backup.failed.not_copied");
    // #1475 — nothing is known of the copies: none is said to be missing.
    expect(byId("blocked-start-no-copy")).toBeNull();
  });

  // UPD-041 — copies that cannot be read leave the backup file.
  it("still takes a backup file when the copies are unreadable", async () => {
    vi.mocked(gateway.getOfferedCopy).mockRejectedValue(new Error("gone"));
    await act(async () => {
      render(<BlockedStart failure={TOO_RECENT} />);
    });
    expect(screen.getByRole("alert")).toHaveTextContent("settings.backup.failed.copies_unreadable");
    expect(byId("blocked-start-no-copy")).toBeNull();
    expect(byId("blocked-start-restore-file")).toBeEnabled();
  });

  // #1475 — the reason the copies were not read stays once a file was tried and let go.
  it("keeps the reason the copies are unreadable after a refused file", async () => {
    vi.mocked(gateway.getOfferedCopy).mockRejectedValue(new Error("gone"));
    vi.mocked(pickBackupFile).mockResolvedValueOnce("/usb/note.folioneer").mockResolvedValue(null);
    vi.mocked(gateway.readRestoreAtStart).mockResolvedValue({
      status: "error",
      error: { code: "Unreadable" },
    });
    await act(async () => {
      render(<BlockedStart failure={TOO_RECENT} />);
    });

    await click("blocked-start-restore-file");
    expect(screen.getByRole("alert")).toHaveTextContent("settings.backup.failed.unreadable");
    await click("blocked-start-restore-file");
    expect(screen.getByRole("alert")).toHaveTextContent("settings.backup.failed.copies_unreadable");
  });

  // UPD-042 — "Install version X…": the version that changed the portfolio, when it is known.
  it("installs the newer version again when the user asks", async () => {
    await open(TOO_RECENT);
    expect(gateway.installLastVersion).not.toHaveBeenCalled();
    expect(byId("blocked-start-install")).toHaveTextContent("0.31.0");

    await click("blocked-start-install");

    await vi.waitFor(() => expect(gateway.installLastVersion).toHaveBeenCalledWith(false));
    expect(byId("blocked-start-title")).toHaveTextContent("blocked_start.install_newer_title");
    expect(byId("blocked-start-restore-copy")).toBeNull();
  });

  it("offers no installation of a version that is not known", async () => {
    await open({ ...TOO_RECENT, version: null });
    expect(byId("blocked-start-install")).toBeNull();
    expect(byId("blocked-start-restore-copy")).not.toBeNull();
  });
});
