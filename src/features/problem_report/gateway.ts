import {
  commands,
  type EmailPlace,
  type ProblemReport,
  type ProblemReportError,
  type ReportRequest,
  type Result,
} from "@/bindings";

/** F3 — the problem report's way to the core (REP). */
export const problemReportGateway = {
  async read(request: ReportRequest): Promise<Result<ProblemReport, ProblemReportError>> {
    return await commands.getProblemReport(request);
  },
  async message(request: ReportRequest): Promise<Result<string, ProblemReportError>> {
    return await commands.getProblemReportMessage(request);
  },
  async send(request: ReportRequest, place: EmailPlace): Promise<Result<null, ProblemReportError>> {
    return await commands.sendProblemReport(request, place);
  },
  async openGuide(inFrench: boolean): Promise<Result<null, ProblemReportError>> {
    return await commands.openGuide(inFrench);
  },
};
