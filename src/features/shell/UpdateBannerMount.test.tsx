import { act, fireEvent, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const told: Record<string, (payload: unknown) => void> = {};
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn((event: string, cb: (event: { payload: unknown }) => void) => {
    told[event] = (payload) => cb({ payload });
    return Promise.resolve(() => {});
  }),
}));
vi.mock("@/bindings", () => ({
  commands: {
    checkForUpdate: vi.fn(() => Promise.resolve({ status: "ok", data: null })),
    downloadUpdate: vi.fn(() => Promise.resolve({ status: "ok", data: null })),
  },
}));
vi.mock("@/lib/store", () => ({
  useAppStore: (select: (state: { appVersion: string }) => unknown) =>
    select({ appVersion: "0.30.0" }),
}));
vi.mock("@/features/problem_report/report_dialog/ProblemReportDialog", () => ({
  ProblemReportDialog: ({ update }: { update: unknown }) => (
    <div id="report">{JSON.stringify(update)}</div>
  ),
}));
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

import { UpdateBannerMount } from "./UpdateBannerMount";

const byId = (id: string) => document.getElementById(id);
const click = (id: string) => fireEvent.click(byId(id) as HTMLElement);

describe("UpdateBannerMount", () => {
  beforeEach(async () => {
    await act(async () => {
      render(<UpdateBannerMount />);
    });
    act(() => told["update:available"]?.({ version: "0.31.0" }));
    click("update-banner-install");
  });

  it("reports a failed download from the line that says so (REP-S13)", () => {
    expect(byId("update-banner-report")).toBeNull();
    act(() => told["update:error"]?.({ code: "OperationFailed" }));
    click("update-banner-report");

    expect(JSON.parse(byId("report")?.textContent ?? "null")).toEqual({
      from: "0.30.0",
      to: "0.31.0",
      failure: { step: "Download", error: "OperationFailed" },
      portfolio: "untouched",
      since: null,
    });
  });
});
