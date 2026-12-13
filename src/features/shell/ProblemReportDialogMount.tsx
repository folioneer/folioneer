import { useNavigate, useSearch } from "@tanstack/react-router";
import { useCallback } from "react";
import { ProblemReportDialog } from "@/features/problem_report";
import { patchModalSearch } from "@/lib/modalSearch";

/**
 * #1031 — the problem report over any page, from the drawer and About (`?modal=problem-report`).
 */
export function ProblemReportDialogMount() {
  const navigate = useNavigate();
  const search = useSearch({ strict: false }) as Record<string, unknown>;
  const close = useCallback(() => {
    patchModalSearch(navigate, { modal: undefined }, { replace: true });
  }, [navigate]);

  return search.modal === "problem-report" ? <ProblemReportDialog onClose={close} /> : null;
}
