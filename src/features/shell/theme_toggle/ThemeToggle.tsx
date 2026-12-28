import { Monitor, Moon, Sun } from "lucide-react";
import { useTranslation } from "react-i18next";
import { type ThemeMode, useThemeToggle } from "./useThemeToggle";

const ICONS: Record<ThemeMode, React.ElementType> = {
  day: Sun,
  night: Moon,
  auto: Monitor,
};

// Label describes the action (next mode), not the current state — per ARIA toggle pattern.
const NEXT_LABEL_KEYS = {
  day: "shell.theme_to_night",
  night: "shell.theme_to_auto",
  auto: "shell.theme_to_day",
} as const satisfies Record<ThemeMode, string>;

export function ThemeToggle() {
  const { t } = useTranslation();
  const { mode, cycle } = useThemeToggle();
  const label = t(NEXT_LABEL_KEYS[mode]);
  const Icon = ICONS[mode];

  // Raw white tokens are intentional: this button lives exclusively inside the
  // fixed-brand indigo header gradient (--color-header-from/to), which never
  // changes in dark mode. White is always accessible on rich indigo (WCAG AA).
  return (
    <button
      id="theme-toggle"
      type="button"
      onClick={cycle}
      aria-label={label}
      title={label}
      className="
        flex items-center justify-center
        w-10 h-10 p-0 m-0
        bg-transparent border-none cursor-pointer
        text-white rounded-xl
        transition-colors duration-150
        hover:bg-white/10
        focus-visible:outline-2 focus-visible:outline-white focus-visible:outline-offset-2
      "
    >
      <Icon className="w-5 h-5" />
    </button>
  );
}
