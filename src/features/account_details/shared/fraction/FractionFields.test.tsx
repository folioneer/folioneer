import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { FractionFields } from "./FractionFields";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const data = { sold: false, quantity: "", cash: "", paidOn: "2026-06-15" };

describe("FractionFields (FRA-024)", () => {
  it("asks the fraction, its cash and the day it was paid once one was sold", () => {
    const onChange = vi.fn();
    const { container, rerender } = render(
      <FractionFields
        idPrefix="x"
        assetLabel="DLT"
        accountCurrency="EUR"
        data={data}
        onChange={onChange}
      />,
    );
    expect(container.querySelector("#x-fraction-quantity")).toBeNull();
    fireEvent.click(screen.getByLabelText("fraction.sold_label"));
    expect(onChange).toHaveBeenCalledWith("sold", true);

    rerender(
      <FractionFields
        idPrefix="x"
        assetLabel="DLT"
        accountCurrency="EUR"
        data={{ ...data, sold: true }}
        onChange={onChange}
        summary={[
          { shown: "recorded 0.3333…", exact: "recorded 0.33333333" },
          { shown: "sold", exact: "sold" },
        ]}
      />,
    );
    expect(container.querySelector("#x-fraction-quantity")).not.toBeNull();
    expect(container.querySelector("#x-fraction-cash")).not.toBeNull();
    expect(container.querySelector("#x-fraction-paid-on")).not.toBeNull();
    // NUM-014 — a quantity cut is read whole on hover.
    expect(screen.getByTitle("recorded 0.33333333")).toHaveTextContent("recorded 0.3333…");
    expect(screen.getByText("sold")).toBeInTheDocument();
  });
});
