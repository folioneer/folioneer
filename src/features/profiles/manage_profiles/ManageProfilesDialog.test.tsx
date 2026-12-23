import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { ManageProfilesDialog } from "./ManageProfilesDialog";

const row = (id: string, accounts: number, archived: number) => ({
  profile: { id, name: id },
  account_count: accounts,
  archived_account_count: archived,
  removable: accounts + archived === 0,
});
const removal = vi.hoisted(() => ({
  pending: null as { id: string; name: string } | null,
  agents: [] as string[],
  confirm: () => {},
}));
vi.mock("./useManageProfiles", () => ({
  useManageProfiles: () => ({
    profiles: [row("Parent", 0, 1), row("Child", 0, 0)],
    error: null,
    pendingRemoval: removal.pending,
    removalAgents: removal.agents,
    confirmRemoval: removal.confirm,
    cancelRemoval: () => {},
    nameDialog: { open: false },
  }),
}));

// PFL-040 / PFL-S1 — a profile with only archived accounts says how many keep it, and is not
// removed; a profile holding nothing says none and is.
it("counts the archived accounts that keep a profile from being removed", async () => {
  render(<ManageProfilesDialog isOpen onClose={() => {}} />);
  await waitFor(() => expect(document.getElementById("manage-profiles-row-Parent")).not.toBeNull());
  expect(document.getElementById("manage-profiles-row-Parent")).toHaveTextContent(
    "profile.manage.archived_count",
  );
  expect(document.getElementById("manage-profiles-row-Child")).not.toHaveTextContent(
    "profile.manage.archived_count",
  );
  expect(document.getElementById("manage-profiles-remove-Parent")).toBeDisabled();
  expect(document.getElementById("manage-profiles-remove-Child")).toBeEnabled();
  expect(screen.getByText("profile.manage.remove_hint")).toBeInTheDocument();
});

// #1199 — the removal is confirmed once: a second click while it is on its way sends nothing.
it("sends one removal for a double click on its confirmation", () => {
  const confirm = vi.fn(() => new Promise<void>(() => {}));
  removal.pending = { id: "Child", name: "Child" };
  removal.confirm = confirm;
  render(<ManageProfilesDialog isOpen onClose={() => {}} />);
  const button = document.getElementById("manage-profiles-remove-confirm") as HTMLButtonElement;

  fireEvent.click(button);
  fireEvent.click(button);

  expect(confirm).toHaveBeenCalledTimes(1);
});

// AGT-100B (#1308, the validated mock) — the confirmation says which AI agents it disconnects.
it("says that removing the profile in use disconnects its AI agents", () => {
  removal.pending = { id: "Child", name: "Child" };
  removal.agents = ["Claude"];
  render(<ManageProfilesDialog isOpen onClose={() => {}} />);
  expect(document.getElementById("manage-profiles-remove-confirm-dialog")).toHaveTextContent(
    "profile.manage.remove_confirm_connected",
  );
});
