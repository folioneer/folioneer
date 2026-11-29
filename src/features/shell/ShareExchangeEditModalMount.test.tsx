import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ShareExchangeEditModalMount } from "./ShareExchangeEditModalMount";

const { mockUseSearch } = vi.hoisted(() => ({ mockUseSearch: vi.fn() }));

vi.mock("@tanstack/react-router", () => ({
  useSearch: () => mockUseSearch(),
  useNavigate: () => vi.fn(),
}));

// Stub the form so the mount renders in isolation; surface what it is given.
vi.mock("@/features/account_details/share_exchange_transaction/ShareExchangeEditModal", () => ({
  ShareExchangeEditModal: ({ shareExchangeId }: { shareExchangeId: string }) => (
    <div data-testid="share-exchange-edit">{shareExchangeId}</div>
  ),
}));

describe("ShareExchangeEditModalMount (SHX-030)", () => {
  beforeEach(() => mockUseSearch.mockReset());

  it("renders nothing without the edit-share-exchange params", () => {
    mockUseSearch.mockReturnValue({ modal: "edit-write-off", editShareExchangeId: "shx-1" });
    const { container } = render(<ShareExchangeEditModalMount />);
    expect(container).toBeEmptyDOMElement();
  });

  it("opens the exchange named in the URL", () => {
    mockUseSearch.mockReturnValue({ modal: "edit-share-exchange", editShareExchangeId: "shx-1" });
    render(<ShareExchangeEditModalMount />);
    expect(screen.getByTestId("share-exchange-edit")).toHaveTextContent("shx-1");
  });
});
