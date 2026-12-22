import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { TabList } from "./TabList";

const TABS = [
  { value: "one", label: "One" },
  { value: "two", label: "Two" },
  { value: "three", label: "Three" },
] as const;

function Tabs() {
  const [selected, setSelected] = useState<(typeof TABS)[number]["value"]>("one");
  return <TabList id="test" label="Tabs" tabs={TABS} selected={selected} onSelect={setSelected} />;
}

describe("TabList", () => {
  it("selects the tab clicked", () => {
    render(<Tabs />);
    fireEvent.click(screen.getByRole("tab", { name: "Two" }));
    expect(screen.getByRole("tab", { selected: true })).toHaveTextContent("Two");
  });

  it.each([
    ["ArrowRight", "One", "Two"],
    ["ArrowLeft", "One", "Three"],
    ["End", "One", "Three"],
  ])("%s goes from %s to %s and moves the focus there", (key, from, to) => {
    render(<Tabs />);
    fireEvent.keyDown(screen.getByRole("tab", { name: from }), { key });
    const tab = screen.getByRole("tab", { name: to });
    expect(tab).toHaveAttribute("aria-selected", "true");
    expect(tab).toHaveFocus();
  });
});
