import { act, fireEvent, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  getFailedUpdate: vi.fn(),
  forgetFailedUpdate: vi.fn(() => Promise.resolve()),
}));
vi.mock("@/features/problem_report/report_dialog/ProblemReportDialog", () => ({
  ProblemReportDialog: ({ update }: { update: unknown }) => (
    <div id="report">{JSON.stringify(update)}</div>
  ),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, vars?: Record<string, unknown>) =>
      vars ? `${key}:${JSON.stringify(vars)}` : key,
  }),
}));

import type { FailedUpdate } from "@/bindings";
import * as gateway from "../gateway";
import { FailedUpdateBanner } from "./FailedUpdateBanner";

const FAILED: FailedUpdate = {
  from: "0.30.0",
  version: "0.31.0",
  step: "Migration",
  error: "MigrationMissing",
  put_back: true,
};
const banner = () => document.getElementById("failed-update-banner");
async function open(failed: FailedUpdate | null) {
  vi.mocked(gateway.getFailedUpdate).mockResolvedValue(failed);
  await act(async () => {
    render(<FailedUpdateBanner />);
  });
}

describe("FailedUpdateBanner", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // UPD-S14, UPD-047 — the version that failed is named, once.
  it("tells a failed update once", async () => {
    await open(FAILED);
    expect(banner()).toHaveTextContent('blocked_start.update_failed:{"version":"0.31.0"}');
    expect(gateway.forgetFailedUpdate).toHaveBeenCalledTimes(1);

    // REP-015 — reported from there, though it was already told.
    fireEvent.click(document.getElementById("failed-update-report") as HTMLElement);
    expect(JSON.parse(document.getElementById("report")?.textContent ?? "null")).toEqual({
      from: "0.30.0",
      to: "0.31.0",
      failure: { step: "Migration", error: "MigrationMissing" },
      portfolio: "put_back",
      since: null,
    });

    fireEvent.click(document.getElementById("failed-update-dismiss") as HTMLElement);
    expect(banner()).toBeNull();
  });

  it("shows nothing when no update failed", async () => {
    await open(null);
    expect(banner()).toBeNull();
    expect(gateway.forgetFailedUpdate).not.toHaveBeenCalled();
  });
});
