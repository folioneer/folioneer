import { act, fireEvent, render } from "@testing-library/react";
import { StrictMode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  installLastVersion: vi.fn(),
  onVersionProgress: vi.fn(),
  openDownloadPage: vi.fn(),
}));
vi.mock("@/features/problem_report/report_dialog/ProblemReportDialog", () => ({
  ProblemReportDialog: ({ update }: { update: unknown }) => (
    <div id="report">{JSON.stringify(update)}</div>
  ),
}));
let language = "en";
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, unknown>) =>
      vars && Object.keys(vars).length > 0 ? `${key}:${JSON.stringify(vars)}` : key,
    i18n: { language },
  }),
}));

import type { StartFailure, VersionInstallError } from "@/bindings";
import * as gateway from "../gateway";
import { BlockedStart } from "./BlockedStart";

const PUT_BACK: StartFailure = {
  kind: "PutBack",
  running: "0.31.0",
  version: "0.30.0",
  error: "MigrationFailed",
  detail: "migration 45 failed",
  backups_dir: "/data/backups",
};

const byId = (id: string) => document.getElementById(id);
const click = async (id: string) => {
  await act(async () => {
    fireEvent.click(byId(id) as HTMLElement);
  });
};
const reported = () => JSON.parse(byId("report")?.textContent ?? "null");
const refuse = (code: VersionInstallError["code"]) =>
  vi.mocked(gateway.installLastVersion).mockResolvedValue({ status: "error", error: { code } });
let progress: (percent: number) => void;

/** A failed migration, its portfolio put back; `attempts` installations asked for since. */
async function open(failure: StartFailure = PUT_BACK) {
  render(
    <StrictMode>
      <BlockedStart failure={failure} />
    </StrictMode>,
  );
  await asked(1);
}
async function asked(attempts: number) {
  await vi.waitFor(() => expect(gateway.installLastVersion).toHaveBeenCalledTimes(attempts));
  await act(async () => {});
}

describe("VersionInstall", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    language = "en";
    vi.mocked(gateway.installLastVersion).mockReturnValue(new Promise(() => {}));
    vi.mocked(gateway.onVersionProgress).mockImplementation((cb) => {
      progress = cb;
      return Promise.resolve(() => {});
    });
  });

  // UPD-045 — after a failed migration it goes back by itself, once, and says so.
  it("goes back to the previous version without asking", async () => {
    await open();

    expect(gateway.installLastVersion).toHaveBeenCalledWith(true);
    expect(byId("blocked-start-title")).toHaveTextContent(
      'blocked_start.going_back_title:{"running":"0.31.0","version":"0.30.0"}',
    );
    expect(byId("blocked-start-message")).toHaveTextContent("blocked_start.put_back");
    expect(byId("blocked-start-installing")).toHaveTextContent("blocked_start.installing");
    expect(document.querySelector("button")).toBeNull();
  });

  // UPD-S15, UPD-046 — a failed return says which version is installed, and can be tried again.
  it("can be tried again after a failure, and then shows the download", async () => {
    refuse("DownloadFailed");
    await open();
    expect(byId("blocked-start-title")).toHaveTextContent("blocked_start.install_title");
    expect(byId("blocked-start-error")).toHaveTextContent("blocked_start.install_failed");
    expect(byId("blocked-start-by-hand")).toHaveTextContent("blocked_start.retry_or_by_hand");

    // REP-015, REP-018 — the report tells the migration, and the return refused since.
    await click("blocked-start-report");
    expect(reported()).toEqual({
      from: "0.30.0",
      to: "0.31.0",
      failure: { step: "Migration", error: "MigrationFailed" },
      portfolio: "put_back",
      since: { version: "0.30.0", error: "DownloadFailed" },
    });

    vi.mocked(gateway.installLastVersion).mockReturnValue(new Promise(() => {}));
    await click("blocked-start-retry");
    await asked(2);

    expect(gateway.installLastVersion).toHaveBeenLastCalledWith(false);
    expect(byId("blocked-start-error")).toBeNull();
    act(() => progress(42));
    expect(document.querySelector('[role="progressbar"]')).toHaveAttribute("aria-valuenow", "42");
    expect(byId("blocked-start-installing")).toHaveTextContent("blocked_start.restarts");
  });

  // UPD-046 — nothing to try again: the download page at once, in the window's language.
  it.each([
    ["CannotReplaceItself", "blocked_start.by_hand_deb"],
    ["NotPublished", "blocked_start.not_published"],
    ["VersionUnknown", "blocked_start.version_unknown"],
  ] as const)("offers the download page alone on %s", async (code, text) => {
    refuse(code);
    vi.mocked(gateway.openDownloadPage).mockResolvedValue({ status: "ok", data: null });
    language = "fr-FR";
    await open();

    expect(byId("blocked-start-error")).toBeNull();
    expect(byId("blocked-start-retry")).toBeNull();
    expect(byId("blocked-start-message")).toHaveTextContent("blocked_start.put_back");
    expect(byId("blocked-start-by-hand")).toHaveTextContent(text);
    await click("blocked-start-download-page");
    expect(gateway.openDownloadPage).toHaveBeenCalledWith(true);
    expect(byId("blocked-start-page-error")).toBeNull();
  });

  it("gives the page's address when it does not open", async () => {
    vi.mocked(gateway.installLastVersion).mockRejectedValue(new Error("no answer"));
    vi.mocked(gateway.openDownloadPage).mockResolvedValueOnce({
      status: "error",
      error: { code: "OperationFailed" },
    });
    await open({ ...PUT_BACK, version: null });
    expect(byId("blocked-start-error")).toHaveTextContent("blocked_start.install_failed_unknown");

    await click("blocked-start-download-page");
    expect(gateway.openDownloadPage).toHaveBeenCalledWith(false);
    expect(byId("blocked-start-page-error")).not.toBeNull();

    vi.mocked(gateway.openDownloadPage).mockRejectedValueOnce(new Error("no answer"));
    await click("blocked-start-download-page");
    expect(byId("blocked-start-page-error")).not.toBeNull();
  });
});
