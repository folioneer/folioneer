import { X } from "lucide-react";
import type React from "react";
import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../button";
import { FormProblem } from "./FormProblem";
import { useModalStack } from "./useModalStack";

interface DialogProps {
  /** F25 — stable id for the dialog surface, targetable from E2E; its close button is `{id}-close`. */
  id: string;
  isOpen: boolean;
  onClose: () => void;
  title: React.ReactNode;
  children: React.ReactNode;
  actions?: React.ReactNode;
  maxWidth?: string;
  disableClose?: boolean;
}

export function Dialog({
  id,
  isOpen,
  onClose,
  title,
  children,
  actions,
  maxWidth = "max-w-md",
  disableClose = false,
}: DialogProps) {
  const { t } = useTranslation("common");
  const titleId = useId();
  // In the stack, so Escape does not reach a modal under this one; it has no Escape of its own.
  useModalStack(isOpen);

  if (!isOpen) return null;

  return (
    <div className="fixed inset-0 z-100 flex items-center justify-center p-4">
      {/* Backdrop */}
      <button
        id={`${id}-backdrop`}
        type="button"
        aria-hidden="true"
        tabIndex={-1}
        className="absolute inset-0 w-full h-full bg-m3-on-surface/40 backdrop-blur-[2px] transition-opacity cursor-default border-none outline-none"
        onClick={disableClose ? undefined : onClose}
      />

      {/* Dialog Surface */}
      <div
        id={id}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className={`relative w-full ${maxWidth} max-h-[calc(100vh-2rem)] bg-m3-surface-container-lowest/85 backdrop-blur-md rounded-[28px] shadow-elevation-4 flex flex-col overflow-hidden animate-in fade-in zoom-in duration-200`}
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-center justify-between px-6 py-4">
          <h3 id={titleId} className="text-xl font-medium text-m3-on-surface">
            {title}
          </h3>
          {!disableClose && (
            <button
              type="button"
              onClick={onClose}
              aria-label={t("action.close")}
              id={`${id}-close`}
              className="p-2 hover:bg-m3-on-surface/5 rounded-full text-m3-on-surface-variant transition-colors"
            >
              <X size={20} />
            </button>
          )}
        </div>

        {/* Content */}
        <div className="px-6 py-2 overflow-y-auto text-m3-on-surface-variant flex-1 min-h-0">
          {children}
        </div>

        {/* Footer Actions */}
        {actions && (
          <div className="flex items-center justify-end gap-2 px-6 py-4 mt-2">{actions}</div>
        )}
      </div>
    </div>
  );
}

interface ConfirmationDialogProps {
  isOpen: boolean;
  onCancel: () => void;
  /** The confirmed action; while the promise it hands back is on its way, both ways to
   *  confirm are disabled and a second click sends nothing. */
  onConfirm: () => void | Promise<unknown>;
  title: string;
  /** What the question is about, shown above it. */
  above?: React.ReactNode;
  message: string;
  /** What is asked before confirming, shown under the message. */
  below?: React.ReactNode;
  confirmLabel: string;
  cancelLabel: string;
  variant?: "default" | "danger";
  /** The confirm button's id; the dialog is `{confirmId}-dialog`. */
  confirmId: string;
  /** Why the confirmed action was refused, told beside the actions (`{confirmId}-error`). */
  error?: string | null;
  /** A second way to confirm, between cancelling and confirming (`{confirmId}-secondary`). */
  secondary?: { label: string; onClick: () => void | Promise<unknown> };
  /** While an action the dialog does not see is on its way, or what it asks `below` is not
   *  done: both ways to confirm are disabled. */
  busy?: boolean;
}

export function ConfirmationDialog({
  isOpen,
  onCancel,
  onConfirm,
  title,
  above,
  message,
  below,
  confirmLabel,
  cancelLabel,
  variant = "default",
  confirmId,
  error,
  secondary,
  busy = false,
}: ConfirmationDialogProps) {
  const waiting = useRef(false);
  const [pending, setPending] = useState(false);
  // A confirmation is given once: a click while the confirmed action answers sends nothing.
  const once = (action: () => void | Promise<unknown>) => () => {
    if (waiting.current) return;
    const answer = action();
    if (!(answer instanceof Promise)) return;
    waiting.current = true;
    setPending(true);
    const done = () => {
      waiting.current = false;
      setPending(false);
    };
    answer.then(done, done);
  };
  const disabled = busy || pending;
  const actions = (
    <div className="flex w-full flex-wrap items-center justify-end gap-3">
      <FormProblem idPrefix={confirmId} error={error ?? undefined} />
      <Button id={`${confirmId}-cancel`} variant="ghost" onClick={onCancel}>
        {cancelLabel}
      </Button>
      {secondary && (
        <Button
          variant="secondary"
          id={`${confirmId}-secondary`}
          data-testid={`${confirmId}-secondary`}
          onClick={once(secondary.onClick)}
          disabled={disabled}
        >
          {secondary.label}
        </Button>
      )}
      <Button
        variant={variant === "danger" ? "danger" : "primary"}
        id={confirmId}
        data-testid={confirmId}
        onClick={once(onConfirm)}
        disabled={disabled}
      >
        {confirmLabel}
      </Button>
    </div>
  );

  return (
    <Dialog
      id={`${confirmId}-dialog`}
      isOpen={isOpen}
      onClose={onCancel}
      title={title}
      actions={actions}
    >
      {above}
      <p className="text-m3-on-surface-variant leading-relaxed">{message}</p>
      {below}
    </Dialog>
  );
}
