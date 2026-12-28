import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ActionMenu } from "./ActionMenu";

const item = (label: string, disabled = false) => ({
  id: `item-${label}`,
  label,
  disabled,
  onSelect: vi.fn(),
});

/** The menu open, its button first given the focus as a user's click would. */
function open() {
  const items = [item("one"), item("two", true), item("three")];
  render(
    <ActionMenu
      id="m"
      label="More"
      items={items}
      more={{ label: "Rare", items: [item("four")] }}
    />,
  );
  const button = screen.getByRole("button", { name: "More" });
  fireEvent.click(button);
  return { button, items, menu: screen.getByRole("menu", { name: "More" }) };
}
const entry = (name: string) => screen.getByRole("menuitem", { name });

// #1528 — the list works with the keyboard and for a screen reader.
describe("ActionMenu", () => {
  it("takes the focus, moves it with the arrows past what is disabled, and gives it back", () => {
    const { button, menu } = open();
    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(entry("one")).toHaveFocus();
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(entry("three")).toHaveFocus();
    fireEvent.keyDown(menu, { key: "End" });
    expect(entry("Rare")).toHaveFocus();
    fireEvent.keyDown(menu, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
    expect(button).toHaveFocus();
  });

  it("unfolds the rarer actions in place, folded again at the next opening", () => {
    const { button } = open();
    expect(entry("Rare")).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(entry("Rare"));
    expect(entry("Rare")).toHaveAttribute("aria-expanded", "true");
    expect(entry("four")).toBeInTheDocument();
    fireEvent.click(document.getElementById("m-backdrop") as HTMLElement);
    fireEvent.click(button);
    expect(screen.queryByRole("menuitem", { name: "four" })).toBeNull();
  });

  it("closes once an action is chosen, on Tab and when the page scrolls, not when it scrolls", () => {
    const { button, items, menu } = open();
    fireEvent.scroll(menu);
    expect(screen.getByRole("menu")).toBeInTheDocument();
    fireEvent.scroll(document);
    expect(screen.queryByRole("menu")).toBeNull();
    fireEvent.click(button);
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Tab" });
    expect(screen.queryByRole("menu")).toBeNull();
    fireEvent.click(button);
    fireEvent.click(entry("three"));
    expect(items[2]?.onSelect).toHaveBeenCalledOnce();
    expect(screen.queryByRole("menu")).toBeNull();
    // The button has the focus again, its name not drawn over what the action opens.
    expect(button).toHaveFocus();
    expect(screen.queryByTestId("icon-button-label")).toBeNull();
  });

  it("closes on Escape with nothing to choose", () => {
    render(<ActionMenu id="m" label="More" items={[item("one", true)]} />);
    fireEvent.click(screen.getByRole("button", { name: "More" }));
    expect(screen.getByRole("menu")).toHaveFocus();
    fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("is not there with nothing to offer", () => {
    render(<ActionMenu id="m" label="More" items={[]} />);
    expect(screen.queryByRole("button")).toBeNull();
  });
});
