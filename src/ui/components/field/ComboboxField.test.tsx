import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect, useRef, useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { ComboboxField } from "./ComboboxField";

interface Item {
  assetId: string;
  assetName: string;
}

const items: Item[] = [
  { assetId: "1", assetName: "Apple Inc" },
  { assetId: "2", assetName: "Banana Corp" },
];

/** More entries than the list shows at once; every other one is a fund. */
const many: Item[] = Array.from({ length: 20 }, (_, index) => ({
  assetId: `many-${index}`,
  assetName: `${index % 2 === 0 ? "Fund" : "Share"} ${index}`,
}));

function Harness({
  onChange = vi.fn(),
  initial = "",
  items: offered = items,
}: {
  onChange?: (id: string) => void;
  initial?: string;
  items?: Item[];
}) {
  const [value, setValue] = useState(initial);
  return (
    <ComboboxField
      id="asset"
      label="Asset"
      items={offered}
      displayKey="assetName"
      idKey="assetId"
      value={value}
      onChange={(id) => {
        setValue(id);
        onChange(id);
      }}
      searchKeys={["assetName"]}
    />
  );
}

function CreateHarness({ onCreateNew }: { onCreateNew: () => void }) {
  const [value, setValue] = useState("");
  return (
    <ComboboxField
      id="asset"
      label="Asset"
      items={items}
      displayKey="assetName"
      idKey="assetId"
      value={value}
      onChange={setValue}
      searchKeys={["assetName"]}
      onCreateNew={onCreateNew}
      createLabel="+ New asset"
    />
  );
}

function FocusedInput() {
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  return <input ref={input} aria-label="Name" />;
}

function WithForm() {
  const [creating, setCreating] = useState(false);
  return (
    <>
      <CreateHarness onCreateNew={() => setCreating(true)} />
      {creating && <FocusedInput />}
    </>
  );
}

describe("ComboboxField", () => {
  // #1531 — a list with nothing to choose says so, above the entry that creates.
  it("says that nothing is there, or that nothing matches what was typed", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const field = (offered: Item[]) => (
      <ComboboxField
        id="asset"
        label="Asset"
        items={offered}
        displayKey="assetName"
        idKey="assetId"
        value=""
        onChange={onChange}
        onCreateNew={vi.fn()}
        createLabel="+ New asset"
        emptyLabel={(typed) => (typed ? `No asset matches ${typed}` : "No asset yet")}
      />
    );
    const offeredNames = () => screen.getAllByRole("option").map((option) => option.textContent);
    const { rerender } = render(field([]));
    await user.click(screen.getByLabelText("Asset"));
    await screen.findByRole("option", { name: "No asset yet" });
    expect(offeredNames()).toEqual(["No asset yet", "+ New asset"]);

    rerender(field(items));
    await user.type(screen.getByLabelText("Asset"), "Quartz");
    const none = await screen.findByRole("option", { name: "No asset matches Quartz" });
    expect(offeredNames()).toEqual(["No asset matches Quartz", "+ New asset"]);
    expect(none).toHaveAttribute("aria-disabled", "true");
    await user.click(none);
    expect(onChange).not.toHaveBeenCalled();

    await user.clear(screen.getByLabelText("Asset"));
    await user.type(screen.getByLabelText("Asset"), "Bana");
    await screen.findByRole("option", { name: "Banana Corp" });
    expect(offeredNames()).toEqual(["Banana Corp", "+ New asset"]);
  });

  // WEB-010B — the item created from the field is chosen by its caller: its name replaces what
  // was typed to look for it.
  it("shows the item its caller chooses over what was typed", async () => {
    const user = userEvent.setup();
    const field = (value: string) => (
      <ComboboxField
        id="asset"
        label="Asset"
        items={items}
        displayKey="assetName"
        idKey="assetId"
        value={value}
        onChange={vi.fn()}
        onCreateNew={vi.fn()}
        createLabel="+ New asset"
      />
    );
    const { rerender } = render(field(""));
    await user.type(screen.getByLabelText("Asset"), "Bana");
    await user.click(await screen.findByRole("option", { name: "+ New asset" }));
    expect(screen.getByLabelText("Asset")).toHaveValue("Bana");
    rerender(field("2"));
    await waitFor(() => expect(screen.getByLabelText("Asset")).toHaveValue("Banana Corp"));
  });

  it("shows the selected item's display value", () => {
    render(<Harness initial="2" />);
    expect(screen.getByLabelText("Asset")).toHaveValue("Banana Corp");
  });

  it("opens the full list on click and selects an item", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);

    // `immediate` opens the dropdown on focus with the full list — no typing needed.
    await user.click(screen.getByLabelText("Asset"));
    await user.click(await screen.findByRole("option", { name: "Apple Inc" }));

    expect(onChange).toHaveBeenCalledWith("1");
  });

  it("offers every entry when nothing is typed", async () => {
    const user = userEvent.setup();
    render(<Harness items={many} />);

    await user.click(screen.getByLabelText("Asset"));

    const options = await screen.findAllByRole("option");
    expect(options.map((option) => option.textContent)).toEqual(many.map((item) => item.assetName));
  });

  it("offers every match of what is typed", async () => {
    const user = userEvent.setup();
    render(<Harness items={many} />);

    await user.type(screen.getByLabelText("Asset"), "Fund");

    await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(10));
  });

  it("offers the create-new option on focus without typing", async () => {
    const user = userEvent.setup();
    const onCreateNew = vi.fn();
    render(<CreateHarness onCreateNew={onCreateNew} />);

    await user.click(screen.getByLabelText("Asset"));
    await user.click(await screen.findByRole("option", { name: "+ New asset" }));

    await waitFor(() => expect(onCreateNew).toHaveBeenCalled());
  });

  // #1583 — the form that creates takes the focus; given back to the field, it opened the list
  // again behind that form, where it took the first click.
  it("leaves the list closed behind the form that creates", async () => {
    const user = userEvent.setup();
    render(<WithForm />);

    await user.click(screen.getByLabelText("Asset"));
    await user.click(await screen.findByRole("option", { name: "+ New asset" }));
    await screen.findByLabelText("Name");
    await new Promise((resolve) => setTimeout(resolve, 100));

    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Name")).toHaveFocus();
  });
});
