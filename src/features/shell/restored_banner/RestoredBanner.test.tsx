import { act, fireEvent, render } from "@testing-library/react";
import { StrictMode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  getRestoredAtStart: vi.fn(),
  forgetRestoredAtStart: vi.fn(() => Promise.resolve()),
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
    i18n: { language: "en" },
  }),
}));

import type { RestoredAtStart } from "@/bindings";
import * as gateway from "../gateway";
import { RestoredBanner } from "./RestoredBanner";

const RESTORED: RestoredAtStart = {
  copied_at: "2027-01-12T08:14:00Z",
  left_by: "0.30.0",
  version_left: "0.31.0",
  version_reached: "0.30.0",
};
const banner = () => document.getElementById("restored-banner");
async function open(restored: RestoredAtStart | null) {
  vi.mocked(gateway.getRestoredAtStart).mockResolvedValue(restored);
  await act(async () => {
    render(
      <StrictMode>
        <RestoredBanner />
      </StrictMode>,
    );
  });
}

describe("RestoredBanner", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // UPD-047 — told with the version and the day, forgotten at once, closed by the user.
  it("tells a restore once", async () => {
    await open(RESTORED);
    expect(banner()).toHaveTextContent("blocked_start.restored_copy:");
    expect(banner()).toHaveTextContent('"version":"0.30.0"');
    expect(banner()).toHaveTextContent('"date":"January 12, 2027"');
    expect(gateway.forgetRestoredAtStart).toHaveBeenCalled();

    fireEvent.click(document.getElementById("restored-dismiss") as HTMLElement);
    expect(banner()).toBeNull();
  });

  it("reports that the user went back (REP-S14)", async () => {
    await open(RESTORED);
    fireEvent.click(document.getElementById("restored-report") as HTMLElement);
    expect(JSON.parse(document.getElementById("report")?.textContent ?? "null")).toEqual({
      from: "0.31.0",
      to: "0.30.0",
      failure: null,
      portfolio: "restored",
      since: null,
    });
  });

  it("says what it knows of a backup file or an unknown version", async () => {
    await open({ ...RESTORED, copied_at: null });
    expect(banner()).toHaveTextContent("blocked_start.restored_file");
    document.body.replaceChildren();
    await open({ ...RESTORED, left_by: null });
    expect(banner()).toHaveTextContent("blocked_start.restored_copy_unknown");
  });

  it("shows nothing, and forgets nothing, when there was no restore", async () => {
    await open(null);
    expect(banner()).toBeNull();
    expect(gateway.forgetRestoredAtStart).not.toHaveBeenCalled();
  });
});
