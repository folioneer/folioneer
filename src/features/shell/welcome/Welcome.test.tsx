import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

vi.mock("react-i18next", () => {
  const t = (key: string) => key;
  return { useTranslation: () => ({ t, i18n: { language: "fr" } }) };
});
const step = vi.hoisted(() => ({ value: "choose" }));
vi.mock("./useWelcome", () => ({
  useWelcome: () => ({ step: step.value, country: null, currency: null, errorKey: null }),
}));
const gateway = vi.hoisted(() => ({ openGuide: vi.fn() }));
vi.mock("@/features/problem_report/gateway", () => ({ problemReportGateway: gateway }));

const { Welcome } = await import("./Welcome");

// #1556 — the agent is told of, as an option: a sentence with nothing to press, and no word of
// it among the three settings.
it("tells of an AI agent from its first step, and asks for none", () => {
  const view = render(<Welcome onAnswered={vi.fn()} onDemo={vi.fn()} />);
  expect(screen.getByText("welcome.agent_text").closest("button, a")).toBeNull();
  expect(screen.queryByRole("button", { name: /agent/ })).not.toBeInTheDocument();

  step.value = "essentials";
  view.rerender(<Welcome onAnswered={vi.fn()} onDemo={vi.fn()} />);
  expect(screen.queryByText(/agent/)).not.toBeInTheDocument();
  step.value = "choose";
});

// #1032 — the first step leads to the guide, the three settings do not.
it("leads to the guide from its first step alone", () => {
  gateway.openGuide.mockResolvedValue({ status: "ok", data: null });
  const view = render(<Welcome onAnswered={vi.fn()} onDemo={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "guide.read" }));
  expect(gateway.openGuide).toHaveBeenCalledWith(true);

  step.value = "essentials";
  view.rerender(<Welcome onAnswered={vi.fn()} onDemo={vi.fn()} />);
  expect(screen.queryByRole("button", { name: "guide.read" })).not.toBeInTheDocument();
});
