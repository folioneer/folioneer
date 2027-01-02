import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AccountDeletionSummary, Asset, TransferToDelete } from "@/bindings";
import i18n from "@/i18n/config";
import { useAppStore } from "@/lib/store";
import { type AccountDeletion, AccountDeletionDialogs } from "./AccountDeletionDialogs";

const nothing: AccountDeletionSummary = {
  holding_count: 0,
  transaction_count: 0,
  fee_schedule_count: 0,
  transfers: [],
};
const transfer = (over: Partial<TransferToDelete>): TransferToDelete => ({
  transfer_id: "t-1",
  date: "2026-03-12",
  asset_id: "fund",
  end: "Sending",
  account_archived: false,
  other_account_id: "sipp",
  other_account_name: "SIPP",
  other_account_archived: false,
  ...over,
});
const onConfirm = vi.fn();
const onClose = vi.fn();
const show = (
  deleteDialog: AccountDeletion["deleteDialog"],
  deleteSummary: AccountDeletionSummary,
) =>
  render(
    <AccountDeletionDialogs
      deletion={{
        deleteData: { id: "isa", name: "ISA" },
        deleteSummary,
        deleteDialog,
        deleteError: null,
        handleDeleteCancel: onClose,
        handleDeleteConfirm: onConfirm,
      }}
    />,
  );
const inPage = (id: string) => document.getElementById(id) as HTMLElement;
const lines = () => screen.getAllByRole("listitem").map((line) => line.textContent);

describe("AccountDeletionDialogs", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    await i18n.changeLanguage("en-GB");
    useAppStore.setState({ assets: [{ id: "fund", name: "Ardent" }] as Asset[] });
  });
  afterEach(async () => {
    useAppStore.setState(useAppStore.getInitialState());
    await i18n.changeLanguage("en");
  });

  // ACC-019 — a second deliberate act, under what is lost.
  it("deletes an account with a history only once its loss is acknowledged", () => {
    show("reinforced", {
      ...nothing,
      holding_count: 4,
      transaction_count: 37,
      fee_schedule_count: 1,
    });
    expect(lines()).toEqual(["4 holdings", "37 transactions", "1 management fee schedule"]);
    expect(inPage("confirm-delete-account-dialog")).toHaveTextContent("past figures will change");
    fireEvent.click(inPage("confirm-delete-account"));
    expect(onConfirm).not.toHaveBeenCalled();

    fireEvent.click(inPage("delete-account-acknowledge"));
    fireEvent.click(inPage("confirm-delete-account"));
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("names only what there is to lose", () => {
    show("reinforced", { ...nothing, transaction_count: 1 });
    expect(lines()).toEqual(["1 transaction"]);
  });

  // ACC-018
  it("deletes an account never used after one confirmation", () => {
    show("standard", nothing);
    expect(inPage("delete-account-acknowledge")).toBeNull();
    fireEvent.click(inPage("confirm-delete-account"));
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  // ACC-019B — each transfer: its date, what moved, the other account, archived or not.
  it("lists the transfers to delete first, and offers no deletion", () => {
    show("blocked", {
      ...nothing,
      transfers: [
        transfer({}),
        transfer({
          transfer_id: "t-2",
          date: "2026-06-04",
          asset_id: "system-cash-gbp",
          end: "Receiving",
          other_account_name: "General account",
        }),
        transfer({
          transfer_id: "t-3",
          date: "2026-09-18",
          asset_id: "system-cash-gbp",
          other_account_name: "Former broker",
          other_account_archived: true,
        }),
      ],
    });
    expect(lines()).toEqual([
      "12/03/2026Ardent to SIPP",
      "04/06/2026Cash from General account",
      "18/09/2026Cash to Former broker (archived: unarchive it first)",
    ]);
    expect(inPage("confirm-delete-account")).toBeNull();
    expect(inPage("delete-account-own-archived")).toBeNull();
    fireEvent.click(inPage("delete-account-blocked-ok"));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  // ACC-S33 — the account to delete is the archived one.
  it("says that the account itself must be unarchived first", () => {
    show("blocked", { ...nothing, transfers: [transfer({ account_archived: true })] });
    expect(inPage("delete-account-own-archived")).toHaveTextContent(
      "“ISA” is archived: unarchive it first.",
    );
  });
});
