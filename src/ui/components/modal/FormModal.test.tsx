import { render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ConfirmationDialog } from "./Dialog";
import { FormModal } from "./FormModal";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("FormModal — stable ids (F25)", () => {
  it("applies the id to the modal panel and the close button", () => {
    render(
      <FormModal id="sample-modal" isOpen onClose={vi.fn()} title="Title">
        content
      </FormModal>,
    );
    const panel = document.querySelector("#sample-modal");
    expect(panel).not.toBeNull();
    expect(panel?.getAttribute("role")).toBe("dialog");
    expect(document.querySelector("#sample-modal-close")).not.toBeNull();
  });

  // #1097 — a confirmation over a form: no id is written twice, each close button has its own.
  it("gives each modal of a stack a close button of its own", () => {
    const closeForm = vi.fn();
    const cancel = vi.fn();
    render(
      <>
        <FormModal id="sample-modal" isOpen onClose={closeForm} title="Form">
          content
        </FormModal>
        <ConfirmationDialog
          confirmId="sample-delete"
          isOpen
          onCancel={cancel}
          onConfirm={vi.fn()}
          title="T"
          message="M"
          confirmLabel="OK"
          cancelLabel="No"
        />
      </>,
    );

    const ids = [...document.querySelectorAll("[id]")].map((element) => element.id);
    expect(new Set(ids).size).toBe(ids.length);
    document.getElementById("sample-delete-dialog-close")?.click();
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(closeForm).not.toHaveBeenCalled();
    document.getElementById("sample-modal-close")?.click();
    expect(closeForm).toHaveBeenCalledTimes(1);
  });
});
