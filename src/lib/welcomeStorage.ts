// #505 — whether the welcome was answered on this computer: skipped, or started from. Until
// then, a portfolio with no account opens it at launch.
const KEY = "welcome_answered";

export function welcomeAnswered(): boolean {
  return localStorage.getItem(KEY) === "true";
}

export function markWelcomeAnswered(): void {
  localStorage.setItem(KEY, "true");
}
