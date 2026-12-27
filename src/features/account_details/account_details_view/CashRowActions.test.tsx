import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAppStore } from "@/lib/store";
import type { HoldingRowViewModel } from "../shared/holdingRowTypes";
import { CashRowActions } from "./CashRowActions";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const cash = (heldQuantity: string) =>
  ({ assetId: "system-cash-eur", isCash: true, heldQuantity }) as unknown as HoldingRowViewModel;

describe("CashRowActions — the account fee (#1226)", () => {
  beforeEach(() => {
    useAppStore.setState({ accounts: [] });
  });

  const show = (heldQuantity: string, readOnly = false) => {
    const onAccountFee = vi.fn();
    render(
      <CashRowActions
        row={cash(heldQuantity)}
        accountId="acc-1"
        readOnly={readOnly}
        onAccountFee={onAccountFee}
        onViewTransactions={vi.fn()}
      />,
    );
    return onAccountFee;
  };

  it("opens the form of the account fee", async () => {
    const onAccountFee = show("500");
    await userEvent.click(screen.getByRole("button", { name: "account_fee.action_record" }));
    expect(onAccountFee).toHaveBeenCalledTimes(1);
  });

  it("is disabled while the account holds no cash", () => {
    show("0");
    expect(screen.getByRole("button", { name: "account_fee.action_record" })).toBeDisabled();
  });

  it("is not offered where nothing may be recorded", () => {
    show("500", true);
    expect(screen.queryByRole("button", { name: "account_fee.action_record" })).toBeNull();
  });
});
