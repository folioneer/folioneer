import { render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { ManageProfilesDialog } from "./ManageProfilesDialog";

const row = (id: string, accounts: number, archived: number) => ({
  profile: { id, name: id },
  account_count: accounts,
  archived_account_count: archived,
  removable: accounts + archived === 0,
});
vi.mock("./useManageProfiles", () => ({
  useManageProfiles: () => ({
    profiles: [row("Parent", 0, 1), row("Child", 0, 0)],
    error: null,
    pendingRemoval: null,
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
