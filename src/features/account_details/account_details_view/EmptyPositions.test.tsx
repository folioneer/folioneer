import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, values?: Record<string, string>) =>
      values ? `${key} ${Object.values(values).join(" | ")}` : key,
  }),
}));

import { EmptyPositions } from "./EmptyPositions";

const HINT =
  "account_details.empty_no_positions_hint account_details.action_open_balance | account_details.add_transaction";

describe("EmptyPositions — an account that holds no position (ACD-034)", () => {
  it("names the two actions that add a position", () => {
    render(<EmptyPositions isAllClosed={false} readOnly={false} width={0} />);
    expect(screen.getByText("account_details.empty_no_positions")).toBeInTheDocument();
    expect(screen.getByText(HINT)).toBeInTheDocument();
  });

  it("names none where nothing is recorded", () => {
    render(<EmptyPositions isAllClosed={false} readOnly width={0} />);
    expect(screen.queryByText(HINT)).toBeNull();
  });

  it("says that the positions are closed, with no action to add one", () => {
    render(<EmptyPositions isAllClosed readOnly={false} width={0} />);
    expect(screen.getByText("account_details.empty_all_closed")).toBeInTheDocument();
    expect(screen.queryByText(HINT)).toBeNull();
  });

  it("is as wide as the window, not as the table beside it, and stays in view", () => {
    render(<EmptyPositions isAllClosed={false} readOnly={false} width={640} />);
    const message = document.getElementById("holdings-empty");
    expect(message).toHaveStyle({ width: "640px" });
    expect(message).toHaveClass("sticky", "left-0");
  });
});
