import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { LinkButton } from "./LinkButton";

describe("LinkButton", () => {
  it("is a button that submits nothing and runs its action", () => {
    const onClick = vi.fn();
    render(
      <LinkButton id="order-list-open" onClick={onClick}>
        Open
      </LinkButton>,
    );
    const button = screen.getByRole("button", { name: "Open" });
    expect(button).toHaveAttribute("id", "order-list-open");
    expect(button).toHaveAttribute("type", "button");
    fireEvent.click(button);
    expect(onClick).toHaveBeenCalledTimes(1);
  });
});
