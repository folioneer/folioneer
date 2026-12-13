import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const { navigate, search } = vi.hoisted(() => ({
  navigate: vi.fn(),
  search: { value: {} as Record<string, unknown> },
}));
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigate,
  useSearch: () => search.value,
}));
vi.mock("@/features/problem_report", () => ({
  ProblemReportDialog: ({ onClose }: { onClose: () => void }) => (
    <button type="button" data-testid="report" onClick={onClose} />
  ),
}));

const { ProblemReportDialogMount } = await import("./ProblemReportDialogMount");

describe("ProblemReportDialogMount (#1031)", () => {
  beforeEach(() => {
    navigate.mockClear();
    search.value = {};
  });

  it("shows the report only when it is asked", () => {
    search.value = { modal: "whats-new" };
    const { container } = render(<ProblemReportDialogMount />);
    expect(container).toBeEmptyDOMElement();
  });

  it("leaves the page's own parameters when it closes", () => {
    search.value = { modal: "problem-report", year: "2026" };
    render(<ProblemReportDialogMount />);
    fireEvent.click(screen.getByTestId("report"));

    const target = navigate.mock.calls[0]?.[0] as
      | { search: (previous: object) => object }
      | undefined;
    expect(target?.search(search.value)).toEqual({ modal: undefined, year: "2026" });
  });
});
