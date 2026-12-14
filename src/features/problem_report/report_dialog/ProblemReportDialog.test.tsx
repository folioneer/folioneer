import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ProblemReport, ReportRequest } from "@/bindings";
import type { ReportedUpdate } from "../update_failure/presenter";

vi.mock("react-i18next", () => {
  const t = (key: string) => key;
  return { useTranslation: () => ({ t }) };
});
vi.mock("@/lib/logger", () => ({ logger: { info: vi.fn(), error: vi.fn() } }));
const gateway = vi.hoisted(() => ({ read: vi.fn(), message: vi.fn(), send: vi.fn() }));
vi.mock("../gateway", () => ({ problemReportGateway: gateway }));

const { ProblemReportDialog } = await import("./ProblemReportDialog");

const AS_OF = "2026-12-13T14:05:02Z";
const report: ProblemReport = {
  build: "Folioneer 0.29.0 Alpha",
  system: "Windows 11",
  log_lines: ["14:02:11  INFO  creating account  name=Axxxxxxxxx"],
  has_log: true,
  as_of: AS_OF,
  recipient: "contact@folioneer.com",
};
const byId = (id: string) => document.getElementById(id) as HTMLElement;
const write = (text: string) =>
  fireEvent.change(byId("problem-report-text"), { target: { value: text } });

/** Writes a text and waits until what goes with it is on screen. */
async function writeAndRead(text: string) {
  write(text);
  await waitFor(() => expect(byId("problem-report-gmail")).toBeEnabled());
}

async function open() {
  const view = render(<ProblemReportDialog onClose={vi.fn()} />);
  await screen.findByText("Folioneer 0.29.0 Alpha · Windows 11");
  return view;
}

describe("ProblemReportDialog (REP, #1031)", () => {
  const writeText = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    gateway.read.mockImplementation(async (request: ReportRequest) => ({
      status: "ok",
      data: request.masked
        ? report
        : { ...report, log_lines: ["14:02:11  INFO  creating account  name=Acme account"] },
    }));
    gateway.message.mockResolvedValue({ status: "ok", data: "the whole message" });
    gateway.send.mockResolvedValue({ status: "ok", data: null });
    writeText.mockReset().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  });

  it("shows all that is added before a text is written, and lets nothing leave (REP-012)", async () => {
    await open();

    expect(byId("problem-report-log")).toHaveTextContent("name=Axxxxxxxxx");
    expect(byId("problem-report-recipient")).toHaveTextContent("contact@folioneer.com");
    expect(byId("problem-report-copy")).toBeDisabled();
    expect(byId("problem-report-gmail")).toBeDisabled();
    write("   ");
    expect(byId("problem-report-gmail")).toBeDisabled();
    expect(byId("problem-report-text")).toHaveAttribute("maxlength", "1000");
  });

  it("tells what happened to an update, and can go without a text (REP-016, REP-S12)", async () => {
    const update: ReportedUpdate = {
      from: "0.30.0",
      to: "0.31.0",
      failure: { step: "Migration", error: "MigrationFailed" },
      portfolio: "put_back",
      since: null,
    };
    render(<ProblemReportDialog update={update} onClose={vi.fn()} />);
    await waitFor(() => expect(byId("problem-report-gmail")).toBeEnabled());

    expect(screen.getByText("problem_report.text_optional")).toBeInTheDocument();
    expect(byId("problem-report-update-error")).toHaveTextContent("MigrationFailed");
    fireEvent.click(byId("problem-report-gmail"));
    await waitFor(() => expect(gateway.send).toHaveBeenCalledTimes(1));
    const sent: ReportRequest = gateway.send.mock.calls[0]?.[0];
    expect(sent.text).toBe("");
    expect(sent.update_failure).toHaveLength(4);
  });

  it("starts masked at each opening, the values shown on purpose (REP-022)", async () => {
    const { unmount } = await open();
    expect(byId("problem-report-mask")).toBeChecked();

    fireEvent.click(byId("problem-report-mask"));
    await waitFor(() => expect(byId("problem-report-log")).toHaveTextContent("Acme account"));
    expect(screen.getByText("problem_report.shown")).toBeInTheDocument();

    unmount();
    await open();
    expect(byId("problem-report-mask")).toBeChecked();
    expect(byId("problem-report-log")).not.toHaveTextContent("Acme account");
  });

  it.each([
    ["gmail", "Gmail"],
    ["outlook", "OutlookCom"],
    ["proton", "ProtonMail"],
    ["email-program", "EmailProgram"],
  ])(
    "opens it with %s, with the lines first shown, and asks whether it did (REP-033, REP-036, REP-S11)",
    async (id, place) => {
      await open();
      expect(byId("problem-report-hint")).toHaveTextContent("problem_report.you_send");
      await writeAndRead("The button stayed grey.");
      fireEvent.click(byId(`problem-report-${id}`));

      await waitFor(() =>
        expect(byId("problem-report-hint")).toHaveTextContent("problem_report.opened"),
      );
      expect(gateway.send).toHaveBeenCalledExactlyOnceWith(
        {
          text: "The button stayed grey.",
          masked: true,
          as_of: AS_OF,
          without_log: "problem_report.no_log",
          update_failure: [],
        },
        place,
      );
      expect(byId(`problem-report-${id}`)).toBeEnabled();
      expect(screen.queryByRole("alert")).toBeNull();
    },
  );

  it("says that the email was not opened, until the text changes (REP-034)", async () => {
    gateway.send.mockResolvedValue({ status: "error", error: { code: "NotOpened" } });
    await open();
    await writeAndRead("text");
    fireEvent.click(byId("problem-report-gmail"));

    expect(await screen.findByRole("alert")).toHaveTextContent("problem_report.error.NotOpened");
    expect(byId("problem-report-hint")).toHaveTextContent("problem_report.you_send");
    write("text again");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("copies the whole message shown, the address on screen for another webmail (REP-033, REP-S4)", async () => {
    await open();
    await writeAndRead("text");
    await act(async () => fireEvent.click(byId("problem-report-copy")));

    expect(gateway.message).toHaveBeenCalledExactlyOnceWith({
      text: "text",
      masked: true,
      as_of: AS_OF,
      without_log: "problem_report.no_log",
      update_failure: [],
    });
    expect(writeText).toHaveBeenCalledWith("the whole message");
    expect(byId("problem-report-recipient")).toHaveTextContent("contact@folioneer.com");
    expect(byId("problem-report-copy")).toHaveTextContent("problem_report.copied");
  });

  it("says that the message could not be copied", async () => {
    writeText.mockRejectedValue(new Error("refused"));
    await open();
    await writeAndRead("text");
    await act(async () => fireEvent.click(byId("problem-report-copy")));

    expect(screen.getByRole("alert")).toHaveTextContent("problem_report.error.copy_failed");
  });

  it("says that it goes without the log, with nothing to mask (REP-013)", async () => {
    gateway.read.mockResolvedValue({
      status: "ok",
      data: { ...report, log_lines: [], has_log: false },
    });
    await open();
    await writeAndRead("text");

    expect(byId("problem-report-no-log")).toHaveTextContent("problem_report.no_log");
    expect(byId("problem-report-mask")).toBeNull();
    expect(byId("problem-report-gmail")).toBeEnabled();
  });

  it.each([
    ["is refused", () => Promise.resolve({ status: "error", error: { code: "EmptyText" } })],
    ["throws", () => Promise.reject(new Error("gone"))],
  ])("lets nothing leave when reading it %s (REP-033)", async (_, read) => {
    gateway.read.mockImplementation(read);
    render(<ProblemReportDialog onClose={vi.fn()} />);

    expect(await screen.findByRole("alert")).toHaveTextContent("problem_report.error.unavailable");
    write("text");
    expect(byId("problem-report-gmail")).toBeDisabled();
    expect(byId("problem-report-copy")).toBeDisabled();
  });

  it("shows the fewer lines a long text leaves room for (REP-031, REP-S5)", async () => {
    await open();
    gateway.read.mockResolvedValue({ status: "ok", data: { ...report, log_lines: [] } });
    write("a long text");

    await waitFor(() => expect(byId("problem-report-log")).toBeNull());
    expect(gateway.read).toHaveBeenLastCalledWith(
      expect.objectContaining({ text: "a long text", as_of: AS_OF }),
    );
  });

  it("lets nothing leave until the lines that go with a shorter text are on screen (REP-033)", async () => {
    const shownFirst = { ...report, log_lines: ["the latest line"] };
    gateway.read.mockResolvedValue({ status: "ok", data: shownFirst });
    await open();
    await writeAndRead("a long text");
    let answer: (value: unknown) => void = () => {};
    gateway.read.mockImplementation(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );

    write("a");
    expect(byId("problem-report-gmail")).toBeDisabled();
    expect(byId("problem-report-copy")).toBeDisabled();

    await act(async () =>
      answer({
        status: "ok",
        data: { ...report, log_lines: ["an older line", "the latest line"] },
      }),
    );
    expect(byId("problem-report-log")).toHaveTextContent("an older line");
    expect(byId("problem-report-gmail")).toBeEnabled();
  });

  it("lets nothing leave until the values shown on purpose are on screen (REP-033)", async () => {
    await open();
    await writeAndRead("text");
    let refuse: (reason: Error) => void = () => {};
    gateway.read.mockImplementation(
      () =>
        new Promise((_, reject) => {
          refuse = reject;
        }),
    );
    fireEvent.click(byId("problem-report-mask"));
    expect(byId("problem-report-gmail")).toBeDisabled();

    await act(async () => refuse(new Error("gone")));
    expect(byId("problem-report-gmail")).toBeDisabled();
    expect(screen.getByRole("alert")).toHaveTextContent("problem_report.error.unavailable");
  });

  it("keeps the latest answer when an earlier one comes late", async () => {
    await open();
    let answerLate: (value: unknown) => void = () => {};
    gateway.read.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerLate = resolve;
        }),
    );
    fireEvent.click(byId("problem-report-mask"));
    fireEvent.click(byId("problem-report-mask"));
    await waitFor(() => expect(gateway.read).toHaveBeenCalledTimes(3));
    await act(async () =>
      answerLate({ status: "ok", data: { ...report, log_lines: ["name=Acme account"] } }),
    );

    expect(byId("problem-report-log")).not.toHaveTextContent("Acme account");
  });
});
