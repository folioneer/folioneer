import { ExternalLink } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/components";
import { useGuideLink } from "./useGuideLink";

interface GuideLinkProps {
  id: string;
  size?: "sm" | "md";
}

/** #1032 (the validated mock) — opens the getting-started guide in the browser. */
export function GuideLink({ id, size }: GuideLinkProps) {
  const { t, i18n } = useTranslation();
  const { refused, openGuide } = useGuideLink();
  return (
    <>
      <Button
        id={id}
        variant="ghost"
        size={size}
        icon={<ExternalLink size={16} />}
        onClick={() => void openGuide(i18n.language)}
      >
        {t("guide.read")}
      </Button>
      {refused && (
        <p id={`${id}-error`} role="alert" className="text-sm text-m3-error">
          {t("guide.not_opened")}
        </p>
      )}
    </>
  );
}
