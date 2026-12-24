import type { ShareExchangeView } from "@/bindings";
import { microPerUnit } from "@/lib/microUnits";

/**
 * SHX-030 — an exchange's average price as its edit form shows it: the cost given up over the
 * quantity given up, as the transfer's is (TRF-057).
 */
export function shareExchangeAveragePriceMicro(exchange: ShareExchangeView): number {
  return microPerUnit(exchange.cost_given, exchange.quantity_given);
}
