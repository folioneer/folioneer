import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Quantity } from "./Quantity";

describe("Quantity (NUM-014)", () => {
  it("gives the exact value of a quantity cut on hover, and to a screen reader alone", () => {
    render(<Quantity shown="0.0123…" exact="0.01234567" />);
    expect(screen.getByTitle("0.01234567")).toHaveTextContent("0.0123…");
    expect(screen.getByText("0.0123…")).toHaveAttribute("aria-hidden", "true");
    expect(screen.getByText("0.01234567")).toHaveClass("sr-only");
  });

  it("adds nothing to a quantity shown whole", () => {
    const { container } = render(<Quantity shown="20" exact={null} />);
    expect(container.innerHTML).toBe("20");
  });
});
