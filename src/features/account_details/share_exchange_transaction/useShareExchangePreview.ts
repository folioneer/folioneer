import { useCallback, useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { ShareExchangeDTO, ShareExchangeError, ShareExchangeView } from "@/bindings";
import { logger } from "@/lib/logger";
import { useLatestCheck } from "@/ui/hooks/useLatestCheck";
import { accountDetailsGateway } from "../gateway";
import { shareExchangeErrorToI18n, type TransferRefusal } from "../shared/takeOutErrors";

/**
 * SHX-052 — the summary is the core's preview of what recording would make; a correction is
 * not previewed. The note changes nothing the preview shows.
 */
export function useShareExchangePreview(
  dto: ShareExchangeDTO | null,
  isCorrection: boolean,
  assetReference: string,
  date: string,
) {
  const { i18n } = useTranslation();
  const previewRequest = useMemo(
    () => (isCorrection || dto === null ? null : { ...dto, note: null }),
    [isCorrection, dto],
  );
  const logFailure = useCallback(
    (cause: unknown) =>
      logger.error("[useShareExchangePreview] the preview failed", { error: cause }),
    [],
  );
  const preview = useLatestCheck<ShareExchangeDTO, ShareExchangeView, ShareExchangeError>(
    previewRequest,
    accountDetailsGateway.previewShareExchange,
    logFailure,
  );

  const refusal = useMemo<TransferRefusal | null>(
    () =>
      preview.error
        ? shareExchangeErrorToI18n(preview.error, assetReference, date, i18n.language)
        : null,
    [preview.error, assetReference, date, i18n.language],
  );

  return { data: preview.data, refusal };
}
