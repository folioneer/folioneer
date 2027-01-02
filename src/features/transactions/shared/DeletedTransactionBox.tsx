import { useTranslation } from "react-i18next";
import { Quantity } from "@/ui/components/quantity/Quantity";
import { messageText } from "@/ui/format/i18n";
import type { DeletedTransaction } from "./deletedTransactionPresenter";

/** #1602 (the validated mock) — the transaction a deletion is asked for, above the question. */
export function DeletedTransactionBox({ id, shown }: { id: string; shown: DeletedTransaction }) {
  const { t } = useTranslation();
  const name = shown.name.map((part) => (typeof part === "string" ? part : messageText(t, part)));
  return (
    <div className="mb-3 rounded-xl bg-m3-surface-container-high px-4 py-3 text-m3-on-surface">
      <p id={`${id}-name`} className="font-medium">
        {name.join(" · ")}
      </p>
      <p id={`${id}-details`} className="text-sm tabular-nums">
        <Quantity {...shown.details} />
      </p>
    </div>
  );
}
