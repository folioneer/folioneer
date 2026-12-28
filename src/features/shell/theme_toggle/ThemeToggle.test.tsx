import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

import { ThemeToggle } from "./ThemeToggle";

describe("ThemeToggle", () => {
  beforeEach(() => {
    localStorage.setItem("theme-mode", "day");
  });

  it("names the mode a click brings, through the translations", () => {
    render(<ThemeToggle />);
    const button = screen.getByRole("button", { name: "shell.theme_to_night" });
    fireEvent.click(button);
    expect(button).toHaveAccessibleName("shell.theme_to_auto");
    fireEvent.click(button);
    expect(button).toHaveAccessibleName("shell.theme_to_day");
  });
});
