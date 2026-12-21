import { act, fireEvent, render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ConfirmationDialog, Dialog } from "./Dialog";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("Dialog — stable ids (F25)", () => {
  it("applies the id to the dialog surface and the close button", () => {
    render(
      <Dialog id="sample-dialog" isOpen onClose={vi.fn()} title="Title">
        content
      </Dialog>,
    );
    const surface = document.querySelector("#sample-dialog");
    expect(surface).not.toBeNull();
    expect(surface?.getAttribute("role")).toBe("dialog");
    expect(document.querySelector("#sample-dialog-close")).not.toBeNull();
  });

  it("derives the ConfirmationDialog surface id from confirmId", () => {
    render(
      <ConfirmationDialog
        isOpen
        onCancel={vi.fn()}
        onConfirm={vi.fn()}
        title="T"
        message="M"
        confirmLabel="OK"
        cancelLabel="No"
        confirmId="confirm-delete-x"
      />,
    );
    expect(document.querySelector("#confirm-delete-x-dialog")).not.toBeNull();
    expect(document.querySelector("#confirm-delete-x")).not.toBeNull();
  });
});

// ACC-014 / AST-014 (#446) — a refused confirmation is told inside the dialog that asked,
// beside its actions.
describe("ConfirmationDialog — a refusal inside the dialog", () => {
  it("shows the error inside the dialog, with a stable id", () => {
    render(
      <ConfirmationDialog
        isOpen
        onCancel={vi.fn()}
        onConfirm={vi.fn()}
        title="T"
        message="M"
        confirmLabel="OK"
        cancelLabel="No"
        confirmId="confirm-delete-x"
        error="Refused"
      />,
    );
    const error = document.querySelector("#confirm-delete-x-error");
    expect(error?.textContent).toBe("Refused");
    expect(error?.getAttribute("role")).toBe("alert");
    expect(document.querySelector("#confirm-delete-x-dialog")?.contains(error ?? null)).toBe(true);
  });

  it("shows no error element without an error", () => {
    render(
      <ConfirmationDialog
        isOpen
        onCancel={vi.fn()}
        onConfirm={vi.fn()}
        title="T"
        message="M"
        confirmLabel="OK"
        cancelLabel="No"
        confirmId="confirm-delete-x"
      />,
    );
    expect(document.querySelector("#confirm-delete-x-error")).toBeNull();
  });
});

describe("ConfirmationDialog — a confirmation is given once (#1199)", () => {
  const renderWaiting = (onConfirm: () => Promise<void>) =>
    render(
      <ConfirmationDialog
        isOpen
        onCancel={vi.fn()}
        onConfirm={onConfirm}
        title="Title"
        message="Message"
        confirmLabel="Delete"
        cancelLabel="Cancel"
        confirmId="sample-confirm"
        secondary={{ label: "Other", onClick: vi.fn() }}
      />,
    );

  it("sends nothing on a second click while the confirmed action is on its way", async () => {
    let finish: () => void = () => {};
    const onConfirm = vi.fn(() => new Promise<void>((resolve) => (finish = resolve)));
    renderWaiting(onConfirm);
    const confirm = document.querySelector("#sample-confirm") as HTMLButtonElement;

    fireEvent.click(confirm);
    fireEvent.click(confirm);

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(confirm).toBeDisabled();
    expect(document.querySelector("#sample-confirm-secondary")).toBeDisabled();
    await act(async () => finish());
    expect(confirm).toBeEnabled();
  });

  it("can be confirmed again once a refused action has answered", async () => {
    const onConfirm = vi.fn(() => Promise.reject(new Error("refused")));
    renderWaiting(onConfirm);
    const confirm = document.querySelector("#sample-confirm") as HTMLButtonElement;

    await act(async () => fireEvent.click(confirm));

    expect(confirm).toBeEnabled();
    fireEvent.click(confirm);
    expect(onConfirm).toHaveBeenCalledTimes(2);
  });
});
