const KEY_PREFIX = "last_account_fee_note_";

/** The note of the last Account Fee recorded in an account, or none when it had none. */
export function getLastAccountFeeNote(accountId: string): string {
  return localStorage.getItem(`${KEY_PREFIX}${accountId}`) ?? "";
}

/** Remember the note an Account Fee was just recorded with, for the account's next one. */
export function setLastAccountFeeNote(accountId: string, note: string): void {
  if (note.trim() === "") localStorage.removeItem(`${KEY_PREFIX}${accountId}`);
  else localStorage.setItem(`${KEY_PREFIX}${accountId}`, note);
}
