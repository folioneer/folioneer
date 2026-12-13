import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/lib/logger";
import { Button } from "@/ui/components/button/Button";
import { Dialog } from "@/ui/components/modal/Dialog";
import { AccountForm } from "../shared/AccountForm";
import { useWrapperLists } from "../useWrapperLists";
import { useAddAccount } from "./useAddAccount";

interface AddAccountModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export function AddAccountModal({ isOpen, onClose }: AddAccountModalProps) {
  const { t } = useTranslation();
  const wrapperLists = useWrapperLists();
  useEffect(() => {
    logger.info("[AddAccountModal] mounted");
  }, []);

  const {
    formData,
    error,
    isSubmitting,
    handleChange,
    setCountry,
    handleSubmit,
    impliedCostBasis,
    profiles,
  } = useAddAccount({
    defaultProfileName: t("profile.default_name"),
    portfolioCountry: wrapperLists?.portfolio_country,
    onSubmitSuccess: onClose,
  });

  const actions = (
    <>
      <Button id="add-account-cancel" variant="secondary" onClick={onClose}>
        {t("action.cancel")}
      </Button>
      <Button
        id="add-account-submit"
        type="submit"
        form="add-account-form"
        variant="primary"
        loading={isSubmitting}
        disabled={isSubmitting || formData.name.trim().length === 0}
      >
        {t("action.add")}
      </Button>
    </>
  );

  return (
    <Dialog
      id="add-account-dialog"
      isOpen={isOpen}
      onClose={onClose}
      title={t("account.add_modal_title")}
      actions={actions}
    >
      <form id="add-account-form" className="py-2" onSubmit={handleSubmit}>
        <AccountForm
          formData={formData}
          handleChange={handleChange}
          setCountry={setCountry}
          wrapperLists={wrapperLists}
          impliedCostBasis={impliedCostBasis}
          profiles={profiles}
          idPrefix="add-account"
        />
        {/* R13 — inline error stays modal open */}
        {error && (
          <p role="alert" className="mt-3 text-sm text-m3-error">
            {t(error.key, error.vars)}
          </p>
        )}
      </form>
    </Dialog>
  );
}
