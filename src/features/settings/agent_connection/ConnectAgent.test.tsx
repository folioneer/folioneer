import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({ getAgentProgramPath: vi.fn() }));
const showSnackbar = vi.fn();
vi.mock("@/ui/components/snackbar/snackbarStore", () => ({ useSnackbar: () => showSnackbar }));
vi.mock("react-i18next", () => {
  const t = (key: string) => key;
  return { useTranslation: () => ({ t }) };
});
vi.mock("@/lib/logger", () => ({ logger: { info: vi.fn(), error: vi.fn() } }));

import * as gateway from "../gateway";
import { ConnectAgent } from "./ConnectAgent";
import { AGENT_CLIENTS, connectionSnippet } from "./presenter";

const PROGRAM = "/home/lea/Applications/Folioneer.AppImage";
const writeText = vi.fn();
const tab = (client: string) =>
  screen.getByRole("tab", { name: `settings.connect_agent.client_${client}` });
const shown = () => screen.getByRole("tabpanel").querySelector("pre")?.textContent;

describe("ConnectAgent", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
    vi.mocked(gateway.getAgentProgramPath).mockResolvedValue({ status: "ok", data: PROGRAM });
  });

  // #865 — each client has its steps and its text, with this computer's path, and "Copy"
  // puts exactly what is shown in the clipboard.
  it("shows and copies each client's text with the running program's path", async () => {
    writeText.mockResolvedValue(undefined);
    render(<ConnectAgent />);
    await screen.findByRole("tablist");

    for (const client of AGENT_CLIENTS) {
      fireEvent.click(tab(client));
      expect(screen.getByText(`settings.connect_agent.steps_${client}`)).toBeInTheDocument();
      expect(shown()).toBe(connectionSnippet(client, PROGRAM));
      expect(shown()).toContain(PROGRAM);

      fireEvent.click(screen.getByRole("button", { name: "settings.connect_agent.copy" }));
      await waitFor(() => expect(writeText).toHaveBeenLastCalledWith(shown()));
    }
    expect(showSnackbar).toHaveBeenLastCalledWith("settings.connect_agent.copied", "success");
  });

  it("says when the clipboard refuses", async () => {
    writeText.mockRejectedValue(new Error("refused"));
    render(<ConnectAgent />);
    fireEvent.click(await screen.findByRole("button", { name: "settings.connect_agent.copy" }));
    await waitFor(() =>
      expect(showSnackbar).toHaveBeenCalledWith("settings.connect_agent.copy_failed", "error"),
    );
  });

  // A text without the path would connect nothing: none is shown, and the reason stays.
  it("says why when the program's path cannot be told", async () => {
    vi.mocked(gateway.getAgentProgramPath).mockResolvedValue({
      status: "error",
      error: { code: "ProgramPathUnknown" },
    });
    render(<ConnectAgent />);
    expect(screen.getByText("settings.connect_agent.loading")).toBeInTheDocument();
    expect(await screen.findByRole("alert")).toHaveTextContent("error.ProgramPathUnknown");
    expect(screen.queryByRole("tablist")).toBeNull();
  });

  it("says so when the path's reading fails", async () => {
    vi.mocked(gateway.getAgentProgramPath).mockRejectedValue(new Error("no answer"));
    render(<ConnectAgent />);
    expect(await screen.findByRole("alert")).toHaveTextContent("error.Unknown");
  });
});
