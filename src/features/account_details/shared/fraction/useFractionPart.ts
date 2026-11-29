import { useCallback, useMemo, useState } from "react";
import type { FractionPartDTO } from "@/bindings";
import { decimalToMicro, decimalToQuantity } from "@/lib/microUnits";
import { validateDate } from "../validateCashForm";

/** A figure as typed: digits, an optional point and sign. */
const FIGURE = /^[+-]?(\d+\.?\d*|\.\d+)$/;

/** FRA-024 — the fraction sold for cash, as typed with its operation. */
export interface FractionFormData {
  sold: boolean;
  quantity: string;
  cash: string;
  /** The day it was paid: the operation's date until typed. */
  paidOn: string;
}

/**
 * FRA-024 — the fraction fields of a split, free shares or a share exchange: off by default;
 * once on, the fraction, the cash credited and the day it was paid, which follows the
 * operation's date until typed. `dto` is null when no fraction was sold, undefined while one
 * of its fields is no figure or no date yet; any figure is sent, the core judging its bounds
 * (F32).
 */
export function useFractionPart(operationDate: string) {
  const [sold, setSold] = useState(false);
  const [quantity, setQuantity] = useState("");
  const [cash, setCash] = useState("");
  const [typedPaidOn, setTypedPaidOn] = useState<string | null>(null);
  const paidOn = typedPaidOn ?? operationDate;

  const dto = useMemo<FractionPartDTO | null | undefined>(() => {
    if (!sold) return null;
    if (!FIGURE.test(quantity.trim()) || !FIGURE.test(cash.trim())) return undefined;
    if (validateDate(paidOn) !== null) return undefined;
    return {
      quantity: decimalToQuantity(quantity),
      cash: decimalToMicro(cash),
      date: typedPaidOn === null ? null : paidOn,
    };
  }, [sold, quantity, cash, paidOn, typedPaidOn]);

  const handleChange = useCallback(
    <K extends keyof FractionFormData>(field: K, value: FractionFormData[K]) => {
      if (field === "sold") setSold(value as boolean);
      if (field === "quantity") setQuantity(value as string);
      if (field === "cash") setCash(value as string);
      if (field === "paidOn") setTypedPaidOn(value as string);
    },
    [],
  );

  return {
    data: { sold, quantity, cash, paidOn } satisfies FractionFormData,
    dto,
    handleChange,
  };
}
