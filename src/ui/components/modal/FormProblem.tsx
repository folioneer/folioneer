import { LinkButton } from "../button/LinkButton";

interface FormProblemProps {
  /** Prefix of the element ids: `{idPrefix}-error` and `{idPrefix}-hint`. */
  idPrefix: string;
  /** Why saving failed or cannot happen, when it concerns no field. Shown as an error. */
  error?: string;
  /** What to do about the error, as a link under it: its words and what it does. */
  remedy?: { id: string; label: string; onClick: () => void } | null;
  /** What to enter to make saving possible. Shown plainly, and only without an error. */
  hint?: string;
}

/**
 * Why a form cannot be saved, beside its actions and always in view: an error, or a plain
 * hint for a field the user has not typed in yet. Renders nothing when there is neither.
 * Sits first in a footer row and pushes the actions to the right.
 */
export function FormProblem({ idPrefix, error, remedy, hint }: FormProblemProps) {
  if (error) {
    const words = (
      <p
        id={`${idPrefix}-error`}
        role="alert"
        className={`text-sm text-m3-error ${remedy ? "" : "mr-auto"}`}
      >
        {error}
      </p>
    );
    if (!remedy) return words;
    return (
      <div className="mr-auto flex flex-col items-start gap-1">
        {words}
        <LinkButton id={remedy.id} className="text-sm font-medium" onClick={remedy.onClick}>
          {remedy.label}
        </LinkButton>
      </div>
    );
  }
  if (hint) {
    return (
      <p
        id={`${idPrefix}-hint`}
        role="status"
        className="mr-auto text-sm text-m3-on-surface-variant"
      >
        {hint}
      </p>
    );
  }
  return null;
}
