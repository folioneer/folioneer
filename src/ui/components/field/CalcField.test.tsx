import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setDisplayLocale } from "@/lib/displayLocale";
import { CalcField } from "./CalcField";

/** Controlled wrapper mirroring how a form hook owns the field value. */
function Harness({ initial = "", onValue }: { initial?: string; onValue?: (v: string) => void }) {
  const [value, setValue] = useState(initial);
  return (
    <>
      <CalcField
        id="calc"
        label="Amount"
        value={value}
        onValueChange={(v) => {
          setValue(v);
          onValue?.(v);
        }}
      />
      <button type="button" onClick={() => setValue("")}>
        reset
      </button>
    </>
  );
}

describe("CalcField", () => {
  // The cases below are written with a dot: the display language is English.
  beforeEach(() => setDisplayLocale("en"));
  afterEach(() => setDisplayLocale("fr"));

  it("renders the label and the initial value", () => {
    render(<Harness initial="1.000000" />);
    expect(screen.getByLabelText("Amount")).toHaveValue("1.000000");
  });

  it("passes a plain number through unchanged and shows no hint", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "120.50" } });
    expect(onValue).toHaveBeenLastCalledWith("120.50");
    expect(screen.queryByText(/^=/)).not.toBeInTheDocument();
  });

  it("shows a live result hint and reports the evaluated value for an expression", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "100*1.2" } });
    expect(screen.getByText("= 120")).toBeInTheDocument();
    expect(onValue).toHaveBeenLastCalledWith("120");
  });

  // TRX-024H — a calculation keeps the eight decimals a quantity carries.
  it("reports a result to the eighth decimal", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "1/3" } });
    expect(onValue).toHaveBeenLastCalledWith("0.33333333");
  });

  // TRX-024H — a tiny result stays a decimal a form can read; float noise stays out of it.
  it.each([
    ["0.00000001*2", "0.00000002"],
    ["2/3", "0.66666667"],
    ["0.000001/2", "0.0000005"],
    ["2.3*100", "230"],
  ])("reports %s as %s", (typed, reported) => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    fireEvent.change(screen.getByLabelText("Amount"), { target: { value: typed } });
    expect(onValue).toHaveBeenLastCalledWith(reported);
  });

  it("commits the result into the field on blur", () => {
    render(<Harness />);
    const input = screen.getByLabelText("Amount");
    fireEvent.change(input, { target: { value: "(100+5)*1.2" } });
    expect(input).toHaveValue("(100+5)*1.2");
    fireEvent.blur(input);
    expect(input).toHaveValue("126");
  });

  it("reports the raw text and shows no hint for an incomplete expression", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "100*" } });
    expect(onValue).toHaveBeenLastCalledWith("100*");
    expect(screen.queryByText(/^=/)).not.toBeInTheDocument();
  });

  it("re-syncs the display when the form resets the value externally", () => {
    render(<Harness initial="50" />);
    const input = screen.getByLabelText("Amount");
    fireEvent.change(input, { target: { value: "10+5" } });
    expect(screen.getByText("= 15")).toBeInTheDocument();
    fireEvent.click(screen.getByText("reset"));
    expect(input).toHaveValue("");
  });

  it("renders an inline error message", () => {
    render(
      <CalcField id="calc" label="Amount" value="" onValueChange={vi.fn()} error="Required" />,
    );
    expect(screen.getByText("Required")).toBeInTheDocument();
  });

  // NUM-010/011 — in English only the dot is a decimal separator: a comma is left as
  // typed and handed to the form as it is, which the form's check refuses.
  it("in English, shows the dot and reads a comma as no number", () => {
    const onValue = vi.fn();
    render(<Harness initial="12.345678" onValue={onValue} />);
    const input = screen.getByLabelText("Amount");
    expect(input).toHaveValue("12.345678");
    fireEvent.change(input, { target: { value: "1,5" } });
    expect(input).toHaveValue("1,5");
    expect(onValue).toHaveBeenLastCalledWith("1,5");
  });
});

// NUM-010/011 — in French the field shows a comma and reads a comma or a dot; the form
// always receives the figure written with a dot.
describe("CalcField — in French", () => {
  beforeEach(() => setDisplayLocale("fr"));

  it("shows a recorded figure with a comma", () => {
    render(<Harness initial="12.345678" />);
    expect(screen.getByLabelText("Amount")).toHaveValue("12,345678");
  });

  it("reads a comma, and hands the form a dot", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    const input = screen.getByLabelText("Amount");
    fireEvent.change(input, { target: { value: "120,50" } });
    expect(input).toHaveValue("120,50");
    expect(onValue).toHaveBeenLastCalledWith("120.50");
  });

  // Owner, 2026-11-07 (#390) — the field keeps what is typed; a space groups thousands,
  // and a dot is no French mark.
  it("reads a space grouping thousands, and keeps what is typed", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    const input = screen.getByLabelText("Amount");
    fireEvent.change(input, { target: { value: "1 200,50" } });
    expect(input).toHaveValue("1 200,50");
    expect(onValue).toHaveBeenLastCalledWith("1200.50");
  });

  it("reads a dot as no number", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    const input = screen.getByLabelText("Amount");
    fireEvent.change(input, { target: { value: "120.50" } });
    expect(input).toHaveValue("120.50");
    expect(Number(onValue.mock.lastCall?.[0])).toBeNaN();
  });

  // NUM-002 — a change of language rewrites what the field shows from the form's value.
  it("follows a change of language", async () => {
    const { default: i18n } = await import("@/i18n/config");
    await act(async () => {
      await i18n.changeLanguage("fr");
    });
    render(<Harness initial="1.5" />);
    const input = screen.getByLabelText("Amount");
    expect(input).toHaveValue("1,5");
    await act(async () => {
      await i18n.changeLanguage("en");
    });
    expect(input).toHaveValue("1.5");
    await act(async () => {
      await i18n.changeLanguage("fr");
    });
    expect(input).toHaveValue("1,5");
  });

  it("computes an expression typed with commas and shows its result with one", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    const input = screen.getByLabelText("Amount");
    fireEvent.change(input, { target: { value: "100*1,25+0,5" } });
    expect(screen.getByText("= 125,5")).toBeInTheDocument();
    expect(onValue).toHaveBeenLastCalledWith("125.5");
    fireEvent.blur(input);
    expect(input).toHaveValue("125,5");
  });
});

// Owner, 2026-11-07 (#390) — in German a dot groups thousands and a comma is the decimal.
describe("CalcField — in German", () => {
  beforeEach(() => setDisplayLocale("de"));
  afterEach(() => setDisplayLocale("fr"));

  it("reads a dot grouping thousands, keeps what is typed, and hands the form a dot", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    const input = screen.getByLabelText("Amount");
    fireEvent.change(input, { target: { value: "1.500,25" } });
    expect(input).toHaveValue("1.500,25");
    expect(onValue).toHaveBeenLastCalledWith("1500.25");
  });

  it("reads a dot that groups no three digits as no number, never as a decimal", () => {
    const onValue = vi.fn();
    render(<Harness onValue={onValue} />);
    fireEvent.change(screen.getByLabelText("Amount"), { target: { value: "1.5" } });
    expect(Number(onValue.mock.lastCall?.[0])).toBeNaN();
  });
});
