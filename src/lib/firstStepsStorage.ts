// #1030 — whether "First steps" left the drawer on this computer: hidden by the user, or every
// step done once (FST context: the window's own). Settings › General brings it back.
const HIDDEN = "first_steps_hidden";
const FINISHED = "first_steps_finished";
// Brought back from Settings: it stays, every step done or not, until hidden again.
const KEPT = "first_steps_kept";

/** Whether the entry left the drawer, hidden or finished. */
export function firstStepsLeftTheMenu(): boolean {
  return localStorage.getItem(HIDDEN) === "true" || localStorage.getItem(FINISHED) === "true";
}

/** Whether the user brought the entry back: it does not leave by itself. */
export function firstStepsKept(): boolean {
  return localStorage.getItem(KEPT) === "true";
}

export function markFirstStepsHidden(): void {
  localStorage.setItem(HIDDEN, "true");
  localStorage.removeItem(KEPT);
}

export function markFirstStepsFinished(): void {
  localStorage.setItem(FINISHED, "true");
}

/** Settings › General — the entry is back in the drawer, until hidden or finished again. */
export function clearFirstStepsLeft(): void {
  localStorage.removeItem(HIDDEN);
  localStorage.removeItem(FINISHED);
  localStorage.setItem(KEPT, "true");
}
