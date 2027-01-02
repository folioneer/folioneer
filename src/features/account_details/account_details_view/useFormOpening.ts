import { useCallback, useState } from "react";

export interface FormOpeningInput {
  /** An archived account: no form opens. */
  isClosedToRecording: boolean;
  /** Reads the account's details again. */
  retry: () => void;
}

/** One form of the account's page: whether it is open, and what opens and closes it. */
export function useFormOpening({ isClosedToRecording, retry }: FormOpeningInput) {
  const [open, setOpen] = useState(false);
  const handleOpen = useCallback(() => {
    if (isClosedToRecording) return;
    setOpen(true);
  }, [isClosedToRecording]);
  const handleClose = useCallback(() => setOpen(false), []);
  const handleSuccess = useCallback(() => {
    setOpen(false);
    retry();
  }, [retry]);
  return { open, handleOpen, handleClose, handleSuccess };
}
