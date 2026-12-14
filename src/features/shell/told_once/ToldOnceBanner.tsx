import { X } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { IconButton } from "@/ui/components";

interface ToldOnceBannerProps {
  id: string;
  dismissId: string;
  onDismiss: () => void;
  children: ReactNode;
}

/** UPD-047, #1125 (the validated mock) — one line under the header, until the user closes it. */
export function ToldOnceBanner({ id, dismissId, onDismiss, children }: ToldOnceBannerProps) {
  const { t } = useTranslation();
  return (
    <div
      id={id}
      role="status"
      className="w-full bg-m3-secondary-container text-m3-on-secondary-container px-4 py-2 flex min-h-[48px] items-center justify-between gap-4 text-sm shrink-0"
    >
      <span>{children}</span>
      <IconButton
        id={dismissId}
        size="sm"
        variant="ghost"
        icon={<X size={16} />}
        aria-label={t("action.close")}
        onClick={onDismiss}
      />
    </div>
  );
}
