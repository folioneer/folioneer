import { act, fireEvent, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  getFailedUpdate: vi.fn(),
  forgetFailedUpdate: vi.fn(() => Promise.resolve()),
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

const FAILED: FailedUpdate = { version: "0.31.0", step: "Migration", error: "MigrationMissing" };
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

    fireEvent.click(document.getElementById("failed-update-dismiss") as HTMLElement);
    expect(banner()).toBeNull();
  });

  it("shows nothing when no update failed", async () => {
    await open(null);
    expect(banner()).toBeNull();
    expect(gateway.forgetFailedUpdate).not.toHaveBeenCalled();
  });
});
