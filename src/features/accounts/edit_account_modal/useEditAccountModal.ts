import { useEffect, useState } from "react";
import type { Account, AccountError, ProfileMoveError, Result } from "@/bindings";
import { logger } from "@/lib/logger";
import type { I18nMessage } from "@/ui/format/i18n";
import { accountGateway } from "../gateway";
import type { AccountFormData } from "../shared/AccountForm";
import { accountMutationErrorToI18n } from "../shared/presenter";
import { useProfileChoices } from "../shared/useProfileChoices";
import { validateAccountCurrency, validateAccountName } from "../shared/validateAccount";
import { useAccounts } from "../useAccounts";

const UNKNOWN_ERROR: I18nMessage = { key: "error.Unknown" };

interface UseEditAccountModalProps {
  account: Account | null;
  onClose: () => void;
}

export function useEditAccountModal({ account, onClose }: UseEditAccountModalProps) {
  const { updateAccount } = useAccounts();

  const [formData, setFormData] = useState<AccountFormData>({
    name: "",
    bank_name: "",
    currency: "EUR",
    management_fees_enabled: false,
    country: "",
    wrapper: "",
    cost_basis_method: "",
    profile_id: "",
    holder: "",
  });
  const [error, setError] = useState<I18nMessage | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);
  // ACC-014 — what the account is once a part of the save went through: a later Save compares the
  // form with it, so a value put back after a partial save is saved too.
  const [lastSaved, setLastSaved] = useState<Account | null>(null);
  const current = lastSaved ?? account;
  // #515 (the validated mock) — the method differs from the account's: its gains recompute.
  const costBasisChanged =
    current !== null &&
    formData.cost_basis_method !== "" &&
    formData.cost_basis_method !== (current.cost_basis_method ?? "WeightedAverage");
  // PFL-031 — the profiles to choose from; a different one moves the account with its history.
  const { list: profiles, error: profilesError } = useProfileChoices();

  const profileChanged =
    current !== null && formData.profile_id !== "" && formData.profile_id !== current.profile_id;
  const profileOf = (id: string | undefined) =>
    profiles?.profiles.find((summary) => summary.profile.id === id)?.profile ?? null;
  const profileMove = profileChanged
    ? { from: profileOf(current?.profile_id), to: profileOf(formData.profile_id) }
    : null;

  // Sync form data when account changes; reset error (R13)
  useEffect(() => {
    if (account) {
      setFormData({
        name: account.name,
        bank_name: account.bank_name,
        currency: account.currency,
        management_fees_enabled: account.management_fees_enabled,
        country: account.country ?? "",
        wrapper: account.wrapper ?? "",
        cost_basis_method: account.cost_basis_method ?? "WeightedAverage",
        profile_id: account.profile_id ?? "",
        holder: account.holder ?? "",
      });
      setLastSaved(null);
      setError(null);
    }
  }, [account]);

  const handleChange = (e: React.ChangeEvent<HTMLInputElement | HTMLSelectElement>) => {
    const { name, value, type } = e.target;
    setFormData((prev) => ({
      ...prev,
      [name]: type === "checkbox" && "checked" in e.target ? e.target.checked : value,
    }));
  };

  // ACC-043 — a change of country keeps the wrapper: any account may hold any wrapper.
  const setCountry = (country: string) => setFormData((prev) => ({ ...prev, country }));

  // ACC-014 — one action of the save: false when it was refused or threw, its error told in the
  // form and Save free again.
  const run = async (
    what: string,
    action: () => Promise<Result<Account, AccountError | ProfileMoveError>>,
    messageOf: (error: AccountError | ProfileMoveError | null) => I18nMessage,
  ): Promise<boolean> => {
    setIsSubmitting(true);
    try {
      const result = await action();
      if (result.status === "ok") {
        setLastSaved(result.data);
        return true;
      }
      logger.warn("[useEditAccountModal] refused", { what, code: result.error.code });
      setError(messageOf(result.error));
    } catch (err) {
      logger.error("[useEditAccountModal] threw", { what, err });
      setError(messageOf(null));
    } finally {
      setIsSubmitting(false);
    }
    return false;
  };
  const told = (error: AccountError | ProfileMoveError | null) =>
    error ? accountMutationErrorToI18n(error) : UNKNOWN_ERROR;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!account) return;

    const validationError =
      validateAccountName(formData.name) ?? validateAccountCurrency(formData.currency);
    if (validationError) {
      setError(validationError);
      return;
    }

    setError(null);

    setIsSubmitting(true);

    const result = await updateAccount({
      id: account.id,
      name: formData.name,
      bank_name: formData.bank_name,
      currency: formData.currency,
      management_fees_enabled: formData.management_fees_enabled,
      country: formData.country || null,
      wrapper: formData.wrapper || null,
    });

    setIsSubmitting(false);

    // R13, R15 — keep modal open on error
    if (result.error) {
      setError(result.error);
      return;
    }

    setLastSaved(result.data);

    // ACC-050 — a changed holder is its own action; no figure moves.
    if (formData.holder.trim() !== (current?.holder ?? "")) {
      const name = () => accountGateway.setAccountHolder(account.id, formData.holder || null);
      if (!(await run("the change of holder", name, told))) return;
    }

    // CBM-030 — a changed method is its own action: the account's history recomputes.
    const method = formData.cost_basis_method;
    if (costBasisChanged && method !== "") {
      const change = () => accountGateway.setAccountCostBasisMethod(account.id, method);
      const failed = () => ({ key: "account.form_cost_basis_change_failed" });
      if (!(await run("the change of method", change, failed))) return;
    }

    // PFL-031 — a move is its own action, made last: once in another profile, the account is out
    // of reach (PFL-051B). A refused move leaves the other changes saved.
    if (profileChanged) {
      const move = () => accountGateway.moveAccountToProfile(account.id, formData.profile_id);
      if (!(await run("the move", move, told))) return;
    }

    onClose();
  };

  return {
    formData,
    // F27 — the profiles that cannot be read show as the form's error.
    error: error ?? profilesError,
    isSubmitting,
    handleChange,
    setCountry,
    handleSubmit,
    costBasisChanged,
    profiles: profiles?.profiles ?? null,
    profileMove,
  };
}
