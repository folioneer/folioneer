import { microToFieldDecimal, quantityToFieldDecimal } from "@/lib/microUnits";
import { useAppStore } from "@/lib/store";
import { shareExchangeAveragePriceMicro } from "../shared/presenter";
import { ShareExchangeModal } from "./ShareExchangeModal";
import { useShareExchangeEdit } from "./useShareExchangeEdit";

interface ShareExchangeEditModalProps {
  /** The exchange corrected as one (SHX-030). */
  shareExchangeId: string;
  onClose: () => void;
  onSubmitSuccess: () => void;
}

/**
 * SHX-030 — the exchange's form for the whole exchange, opened from any of its parts in a
 * journal: the exchange read as one (SHX-050), then what its account holds of the asset given
 * up. A failed read shows its message and closes the form.
 */
export function ShareExchangeEditModal({
  shareExchangeId,
  onClose,
  onSubmitSuccess,
}: ShareExchangeEditModalProps) {
  const accounts = useAppStore((s) => s.accounts);
  const assets = useAppStore((s) => s.assets);
  const loaded = useShareExchangeEdit(shareExchangeId, onClose);

  if (loaded === null) return null;

  const { exchange, heldQuantity } = loaded;
  const given = assets.find((a) => a.id === exchange.asset_given_id);
  const received = assets.find((a) => a.id === exchange.asset_received_id);
  const account = accounts.find((a) => a.id === exchange.account_id);
  const field = (micros: number | null) => (micros === null ? "" : microToFieldDecimal(micros));

  return (
    <ShareExchangeModal
      isOpen
      onClose={onClose}
      accountId={exchange.account_id}
      target={{
        assetId: exchange.asset_given_id,
        assetName: given?.name ?? "",
        assetReference: given?.reference ?? "",
        assetCurrency: given?.currency ?? "",
        heldQuantity,
        averagePriceMicro: shareExchangeAveragePriceMicro(exchange),
        accountName: account?.name ?? "",
        accountCurrency: account?.currency ?? "",
      }}
      receivable={
        received
          ? [
              {
                id: received.id,
                name: received.name,
                reference: received.reference,
                currency: received.currency,
              },
            ]
          : []
      }
      onSubmitSuccess={onSubmitSuccess}
      editMode={{
        shareExchangeId: exchange.share_exchange_id,
        assetReceivedId: exchange.asset_received_id,
        initialDate: exchange.date,
        initialGiven: quantityToFieldDecimal(exchange.quantity_given),
        initialReceived: quantityToFieldDecimal(exchange.quantity_received),
        initialValue: field(exchange.value_received),
        initialValueRate: exchange.value_received === null ? "" : field(exchange.value_rate),
        initialCash: field(exchange.cash_paid),
        initialCashRate: field(exchange.cash_rate),
        initialGivenQuantity: exchange.quantity_given,
        initialNote: exchange.note ?? "",
        initialSpinOff: exchange.spin_off,
        initialPercentage: field(exchange.spin_off_percentage),
      }}
    />
  );
}
