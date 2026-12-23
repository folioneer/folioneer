import { act, fireEvent, render } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { ProfileChangeDialog } from "./ProfileChangeDialog";

const change = {
  from: { id: "default-profile", name: null },
  to: { id: "p-1", name: "Parents" },
  agents: ["Claude"],
};

// AGT-100D (#1308, the validated mock) — shown only for a change that disconnects an AI agent;
// cancelling and confirming are told apart.
it("asks for the owner's word before the profile changes", async () => {
  const cancel = vi.fn();
  const confirm = vi.fn(() => Promise.resolve());
  const byId = (id: string) => document.getElementById(id) as HTMLElement;
  const { rerender } = render(
    <ProfileChangeDialog change={null} onCancel={cancel} onConfirm={confirm} />,
  );
  expect(byId("profile-switch-confirm-dialog")).toBeNull();

  rerender(<ProfileChangeDialog change={change} onCancel={cancel} onConfirm={confirm} />);
  expect(byId("profile-switch-confirm-dialog")).toHaveTextContent("profile.change.message");
  fireEvent.click(byId("profile-switch-confirm-cancel"));
  expect(cancel).toHaveBeenCalledTimes(1);
  expect(confirm).not.toHaveBeenCalled();
  await act(async () => {
    fireEvent.click(byId("profile-switch-confirm"));
  });
  expect(confirm).toHaveBeenCalledTimes(1);
});
