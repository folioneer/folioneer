import type { LucideIcon } from "lucide-react";

interface NavigationItemProps {
  id: string;
  icon: LucideIcon;
  label: string;
  /** Whether the drawer is open: collapsed, the icon shows alone. */
  isOpen: boolean;
  isActive?: boolean;
  onClick: () => void;
}

/** An entry of the navigation drawer: its icon, and its label while the drawer is open. */
export function NavigationItem({
  id,
  icon: Icon,
  label,
  isOpen,
  isActive = false,
  onClick,
}: NavigationItemProps) {
  return (
    <button
      type="button"
      id={id}
      onClick={onClick}
      aria-label={label}
      className={`w-full m3-navigation-item ${isActive ? "m3-navigation-item-active" : ""} ${isOpen ? "" : "justify-center px-0"}`}
    >
      <Icon size={24} />
      {isOpen && <span>{label}</span>}
    </button>
  );
}
