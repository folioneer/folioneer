import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { SelectField } from "./SelectField";
import { TextField } from "./TextField";

describe.each([
  ["TextField", TextField],
  ["SelectField", SelectField],
])("%s — what describes it", (_, Field) => {
  const field = (error?: string) => {
    render(
      <>
        <Field id="f" label="Reference" options={[]} error={error} aria-describedby="hint" />
        <p id="hint">Proposed</p>
      </>,
    );
    return screen.getByLabelText("Reference");
  };

  it("is its hint without an error", () => {
    expect(field()).toHaveAccessibleDescription("Proposed");
  });

  it("is its error, then its hint", () => {
    expect(field("Required")).toHaveAccessibleDescription("Required Proposed");
  });
});
