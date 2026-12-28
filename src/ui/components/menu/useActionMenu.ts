import {
  type KeyboardEvent,
  type MouseEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

/** The room kept between the menu and its button, then between the menu and the window. */
const GAP = 4;
const MARGIN = 8;

/**
 * The menu item a key moves the focus to, among `count` items with item `at` focused (-1:
 * none): Down and Up step and wrap, Home and End reach the first and the last. `null` for
 * any other key, or an empty menu. Pure.
 */
export function menuItemForKey(key: string, at: number, count: number): number | null {
  if (count === 0) return null;
  switch (key) {
    case "ArrowDown":
      return at + 1 >= count ? 0 : at + 1;
    case "ArrowUp":
      return at <= 0 ? count - 1 : at - 1;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

/** Where a menu's top sits: under its button, or higher where the window ends. Pure. */
export function menuTop(buttonBottom: number, menuHeight: number, windowHeight: number): number {
  return Math.max(MARGIN, Math.min(buttonBottom + GAP, windowHeight - menuHeight - MARGIN));
}

/**
 * A menu drawn on the page, outside any scrolling area, from the place of the button that
 * opens it. It takes the focus when it opens and gives it back when it closes; a scroll
 * outside it closes it, since its button has moved.
 */
export function useActionMenu() {
  const button = useRef<HTMLButtonElement | null>(null);
  const menu = useRef<HTMLDivElement>(null);
  const [isOpen, setIsOpen] = useState(false);
  const [isMoreOpen, setIsMoreOpen] = useState(false);
  const [place, setPlace] = useState({ left: 0, top: 0 });

  const toggle = useCallback((event: MouseEvent<HTMLButtonElement>) => {
    button.current = event.currentTarget;
    setIsMoreOpen(false);
    setIsOpen((open) => !open);
  }, []);

  const close = useCallback(() => {
    setIsOpen(false);
    button.current?.focus({ preventScroll: true });
  }, []);

  const putInPlace = useCallback(() => {
    if (!button.current || !menu.current) return;
    const { left, bottom } = button.current.getBoundingClientRect();
    setPlace({ left, top: menuTop(bottom, menu.current.offsetHeight, window.innerHeight) });
  }, []);

  // Placed again once its group is unfolded, which makes it taller.
  // biome-ignore lint/correctness/useExhaustiveDependencies: what changes the menu's height
  useLayoutEffect(putInPlace, [isOpen, isMoreOpen, putInPlace]);

  useEffect(() => {
    if (!isOpen) return;
    // With nothing to choose the menu itself takes the focus, so that its keys still answer.
    const first = menu.current?.querySelector<HTMLButtonElement>(
      '[role="menuitem"]:not([disabled])',
    );
    (first ?? menu.current)?.focus({ preventScroll: true });
    const closeOnScroll = (event: Event) => {
      if (!menu.current?.contains(event.target as Node)) close();
    };
    window.addEventListener("scroll", closeOnScroll, true);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("scroll", closeOnScroll, true);
      window.removeEventListener("resize", close);
    };
  }, [isOpen, close]);

  const handleKey = (event: KeyboardEvent<HTMLDivElement>) => {
    // The page behind the menu has its own keys, a table's row among them.
    event.stopPropagation();
    if (event.key === "Escape" || event.key === "Tab") {
      close();
      return;
    }
    const items = [
      ...event.currentTarget.querySelectorAll<HTMLButtonElement>(
        '[role="menuitem"]:not([disabled])',
      ),
    ];
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    const target = menuItemForKey(event.key, at, items.length);
    if (target === null) return;
    event.preventDefault();
    items[target]?.focus();
  };

  return {
    menu,
    isOpen,
    isMoreOpen,
    place,
    toggle,
    toggleMore: () => setIsMoreOpen((open) => !open),
    close,
    handleKey,
  };
}
