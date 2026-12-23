import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AccountError,
  AgentConnectionError,
  AgentConnectionState,
  BackupError,
  BackupSummary,
  Capabilities,
  CurrencyError,
  DemoError,
  DemoState,
  Event,
  FailedUpdate,
  FeeGenerationError,
  FirstSteps,
  OfferedCopy,
  PriceFreshness,
  PriceFreshnessError,
  ProfileError,
  ProfileList,
  RateHistoryBackfillError,
  ReferenceCurrency,
  RestoredAtStart,
  RestoreSource,
  Result,
  SessionRemoval,
  StartFailure,
  UpdateError,
  VersionInstallError,
  WrapperLists,
} from "@/bindings";
import { commands, events } from "@/bindings";

// MKT-211 — what this build can do, read once at start-up by the app store.
export function getCapabilities(): Promise<Capabilities> {
  return commands.getCapabilities();
}

// FST-010 — which first steps are done, read by the app store for the drawer and its page.
export function getFirstSteps(): Promise<FirstSteps> {
  return commands.getFirstSteps();
}

// DEM-018 — whether a demo is available, for the country and for the welcome (DEM-011A), and
// whether it is open.
export function getDemoState(): Promise<DemoState> {
  return commands.getDemoState(navigator.language);
}

// DEM-013 — the banner's "Leave the demo".
export function leaveDemo(): Promise<Result<null, DemoError>> {
  return commands.leaveDemo();
}

// PFL-012 / PFL-023 — the header's profile chip reads the profiles and the one in use.
export function listProfiles(): Promise<Result<ProfileList, ProfileError>> {
  return commands.listProfiles();
}

// PFL-032 — another profile becomes the one in use.
export function setProfileInUse(profileId: string): Promise<Result<null, ProfileError>> {
  return commands.setProfileInUse(profileId);
}

// PFL-034 — the profiles or their counts changed.
export function onProfilesChanged(callback: () => void): Promise<UnlistenFn> {
  return events.event.listen((event) => {
    const type = event.payload.type;
    if (type === "ProfileUpdated" || type === "AccountUpdated") {
      callback();
    }
  });
}

// AGT-036 — who asks to connect and who is connected.
export function getAgentConnectionState(): Promise<AgentConnectionState> {
  return commands.getAgentConnectionState();
}

// AGT-032 — the owner's answer to a connection request.
export function answerAgentConnection(
  requestId: number,
  allow: boolean,
): Promise<Result<null, AgentConnectionError>> {
  return commands.answerAgentConnection(requestId, allow);
}

// AGT-081 — the owner's answer to an agent's removal request.
export function answerRemovalRequest(
  requestId: number,
  remove: boolean,
): Promise<Result<null, AgentConnectionError>> {
  return commands.answerRemovalRequest(requestId, remove);
}

// AGT-088 — the owner's answer to an agent's change request.
export function answerChangeRequest(
  requestId: number,
  change: boolean,
): Promise<Result<null, AgentConnectionError>> {
  return commands.answerChangeRequest(requestId, change);
}

// AGT-091 — the owner's answer to an agent's replacement request.
export function answerReplacementRequest(
  requestId: number,
  replace: boolean,
): Promise<Result<null, AgentConnectionError>> {
  return commands.answerReplacementRequest(requestId, replace);
}

// AGT-111 — the owner's answer to an agent's request to archive or unarchive an account.
export function answerArchivingRequest(
  requestId: number,
  accept: boolean,
): Promise<Result<null, AgentConnectionError>> {
  return commands.answerArchivingRequest(requestId, accept);
}

// AGT-034 — the owner disconnects an agent.
export function disconnectAgent(sessionId: number): Promise<Result<null, AgentConnectionError>> {
  return commands.disconnectAgent(sessionId);
}

// AGT-053 — the owner removes everything a connected agent's session recorded.
export function removeAgentRecordings(
  sessionId: number,
): Promise<Result<SessionRemoval, AgentConnectionError>> {
  return commands.removeAgentRecordings(sessionId);
}

// AGT-036 — the agent connection changed: a request, a session, the setting.
export function onAgentConnectionChanged(callback: () => void): Promise<UnlistenFn> {
  return events.event.listen((event) => {
    if (event.payload.type === "AgentConnectionChanged") {
      callback();
    }
  });
}

// MKT-202 — the header's price item reads its two figures through the shell's gateway (F26).
export function getPriceFreshness(): Promise<Result<PriceFreshness, PriceFreshnessError>> {
  return commands.getPriceFreshness();
}

// MKT-203 — the kind of every backend event, for the price item to pick what concerns it.
export function subscribeToEvents(callback: (type: Event["type"]) => void): Promise<UnlistenFn> {
  return events.event.listen((event) => callback(event.payload.type));
}

// UPD-041 — the copy offered in place of a portfolio too recent; `null` when none can be read.
export function getOfferedCopy(): Promise<Result<OfferedCopy | null, BackupError>> {
  return commands.getOfferedCopy();
}

// BAK-029 — what a backup file or a copy holds, before it takes the portfolio's place.
export function readRestoreAtStart(
  source: RestoreSource,
): Promise<Result<BackupSummary, BackupError>> {
  return commands.readRestoreAtStart(source);
}

// BAK-029 — restores it, then the application restarts: only a refusal is answered.
export function restoreAtStart(source: RestoreSource): Promise<Result<null, BackupError>> {
  return commands.restoreAtStart(source);
}

// UPD-047 — the restore of a refused start, until it is told, then forgotten.
export function getRestoredAtStart(): Promise<RestoredAtStart | null> {
  return commands.getRestoredAtStart();
}

export function forgetRestoredAtStart(): Promise<void> {
  return commands.forgetRestoredAtStart();
}

// UPD-047 — the update that failed, until the version used before has told it.
export function getFailedUpdate(): Promise<FailedUpdate | null> {
  return commands.getFailedUpdate();
}

export function forgetFailedUpdate(): Promise<void> {
  return commands.forgetFailedUpdate();
}

// UPD-042, UPD-045 — the version that last opened the portfolio takes the place of this one, then
// the application restarts: only a refusal is answered.
export function installLastVersion(automatic: boolean): Promise<Result<null, VersionInstallError>> {
  return commands.installLastVersion(automatic);
}

export function onVersionProgress(cb: (percent: number) => void): Promise<UnlistenFn> {
  return listen<number>("version:progress", (event) => cb(event.payload));
}

// UPD-046 — the page every version is downloaded from.
export function openDownloadPage(inFrench: boolean): Promise<Result<null, UpdateError>> {
  return commands.openDownloadPage(inFrench);
}

export const shellGateway = {
  // UPD-018 — the failure that stopped the portfolio from opening.
  onMigrationError(cb: (failure: StartFailure) => void): Promise<UnlistenFn> {
    return listen<StartFailure>("db:migration_error", (event) => cb(event.payload));
  },

  // UPD-018A — the same failure, read once the window is ready: the core opens the portfolio
  // before the window listens, so the event alone can be lost.
  getStartupFailure(): Promise<StartFailure | null> {
    return commands.getStartupFailure();
  },

  // FEE-040 — apply every due recurring fee deduction (lazy catch-up on app start).
  applyDueFeeDeductions(): Promise<Result<null, FeeGenerationError>> {
    return commands.applyDueFeeDeductions();
  },

  getDemoState,
  getFirstSteps,
  leaveDemo,
  getAgentConnectionState,
  answerAgentConnection,
  disconnectAgent,
  removeAgentRecordings,
  onAgentConnectionChanged,
  getPriceFreshness,
  subscribeToEvents,
};

// GPF-011 / FXR-127 — the reference currency every total is reported in, with its choices.
export function getReferenceCurrency(): Promise<Result<ReferenceCurrency, CurrencyError>> {
  return commands.getReferenceCurrency();
}

// #505 — the welcome's "Explore the demo" (DEM-010 to DEM-016): before a country is chosen, the
// demo of this computer's language (DEM-011A).
export function openDemo(): Promise<Result<null, DemoError>> {
  return commands.openDemo(navigator.language);
}

// #505 — the welcome's reference currency (FXR-123, FXR-126).
export function setReferenceCurrency(currency: string): Promise<Result<null, CurrencyError>> {
  return commands.setReferenceCurrency(currency);
}

// FXR-130 — a new reference currency's rate histories, fetched as Settings does.
export function backfillCurrencyRateHistory(): Promise<Result<number, RateHistoryBackfillError>> {
  return commands.backfillCurrencyRateHistory();
}

// ACC-041A / ACC-041E — the portfolio's country, with the countries it may be set to.
export function getWrapperLists(): Promise<Result<WrapperLists, AccountError>> {
  return commands.getWrapperLists();
}

// ACC-041A to ACC-041D — the welcome's portfolio country.
export function setPortfolioCountry(country: string): Promise<Result<null, CurrencyError>> {
  return commands.setPortfolioCountry(country);
}
