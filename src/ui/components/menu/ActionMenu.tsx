import { AlertTriangle, ChevronRight, MoreHorizontal } from "lucide-react";
import { createPortal } from "react-dom";
import { IconButton } from "../button/IconButton";
import { useActionMenu } from "./useActionMenu";

export interface ActionMenuItem {
  id: string;
  /** Already translated, as every text here. */
  label: string;
  onSelect: () => void;
  disabled?: boolean;
}

/** A sentence to act on, with its own answers, at the top of the menu. */
interface ActionMenuNotice {
  id: string;
  text: string;
  answers: ActionMenuItem[];
}

interface ActionMenuProps {
  id: string;
  /** The name of the button and of the menu it opens. */
  label: string;
  notices?: ActionMenuNotice[];
  items: ActionMenuItem[];
  /** The rarer actions, in a group folded at first. */
  more?: { label: string; items: ActionMenuItem[] };
}

const ITEM =
  "flex w-full items-center gap-2 px-4 py-2 text-left text-sm hover:enabled:bg-m3-on-surface/5 disabled:cursor-not-allowed disabled:opacity-50 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-m3-primary";

/** A "…" button that opens a named list of actions. Renders nothing with nothing to offer. */
export function ActionMenu({ id, label, notices = [], items, more }: ActionMenuProps) {
  const { menu, isOpen, isMoreOpen, place, toggle, toggleMore, close, handleKey } = useActionMenu();
  const rarer = more?.items ?? [];
  if (notices.length + items.length + rarer.length === 0) return null;

  const entry = (item: ActionMenuItem, indent = "", describedBy?: string) => (
    <button
      key={item.id}
      type="button"
      role="menuitem"
      id={item.id}
      disabled={item.disabled}
      aria-describedby={describedBy}
      onClick={() => {
        close();
        item.onSelect();
      }}
      className={`${ITEM} ${indent}`}
    >
      {item.label}
    </button>
  );
  const line = <hr className="my-1 border-m3-outline-variant" />;

  return (
    <>
      <IconButton
        id={id}
        icon={<MoreHorizontal size={16} />}
        size="xs"
        shape="round"
        // Its name is not shown over what the chosen action opens, once the focus is back on it.
        tooltip={!isOpen}
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={isOpen}
        onClick={toggle}
        className={isOpen ? "bg-m3-on-surface/10" : ""}
      />
      {isOpen &&
        createPortal(
          <>
            <button
              type="button"
              id={`${id}-backdrop`}
              aria-hidden="true"
              tabIndex={-1}
              className="fixed inset-0 z-50 cursor-default border-none bg-transparent"
              onClick={close}
            />
            <div
              ref={menu}
              id={`${id}-list`}
              role="menu"
              aria-label={label}
              tabIndex={-1}
              onKeyDown={handleKey}
              // What happens in the menu is not the row's behind it.
              onDoubleClick={(event) => event.stopPropagation()}
              style={{ left: place.left, top: place.top }}
              className="fixed z-50 max-h-[calc(100vh-16px)] w-80 overflow-y-auto rounded-2xl bg-m3-surface-container py-2 text-m3-on-surface shadow-elevation-3"
            >
              {notices.map((notice) => (
                // biome-ignore lint/a11y/useSemanticElements: a menu holds groups, not fieldsets
                <div key={notice.id} role="group" aria-labelledby={notice.id}>
                  <p
                    id={notice.id}
                    className="flex items-start gap-1.5 px-4 py-1 text-xs text-m3-warning"
                  >
                    <AlertTriangle size={12} className="mt-0.5 shrink-0" aria-hidden="true" />
                    {notice.text}
                  </p>
                  {notice.answers.map((answer) => entry(answer, "pl-9", notice.id))}
                  {line}
                </div>
              ))}
              {items.map((item) => entry(item))}
              {more && rarer.length > 0 && (
                <>
                  {items.length > 0 && line}
                  <button
                    type="button"
                    role="menuitem"
                    id={`${id}-more`}
                    aria-expanded={isMoreOpen}
                    onClick={toggleMore}
                    className={ITEM}
                  >
                    <ChevronRight
                      size={14}
                      aria-hidden="true"
                      className={`transition-transform ${isMoreOpen ? "rotate-90" : ""}`}
                    />
                    {more.label}
                  </button>
                  {isMoreOpen && rarer.map((item) => entry(item, "pl-9"))}
                </>
              )}
            </div>
          </>,
          document.body,
        )}
    </>
  );
}
