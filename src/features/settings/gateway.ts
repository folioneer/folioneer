import { open } from "@tauri-apps/plugin-dialog";
import {
  type AccountError,
  type AgentConnectionError,
  type AgentConnectionState,
  type CurrencyError,
  commands,
  type DataExportError,
  type DemoError,
  type ExportFormat,
  type ExportReport,
  events,
  type FetchAllAssetPricesError,
  type PortfolioSyncError,
  type PriceProviderChoice,
  type PriceProviderChoiceError,
  type RateHistoryBackfillError,
  type ReferenceCurrency,
  type Result,
  type ScheduledFetchError,
  type ScheduledFetchStatus,
  type SyncError,
  type SyncFolderState,
  type SyncReportView,
  type SyncStatusView,
  type WrapperLists,
} from "../../bindings";

/**
 * Gateway for the Settings feature's scheduled-fetch (SPF-010–061) and sync
 * (SYN) commands. Centralizes all Tauri command calls for the feature (the only
 * file allowed to touch `commands.*`, F3). Each function is a pass-through
 * (F27) matching the `bindings.ts` signature.
 */
export async function getPriceProviderChoice(): Promise<PriceProviderChoice> {
  return await commands.getPriceProviderChoice();
}

export async function setPriceProviderChoice(
  chosen: string | null,
): Promise<Result<PriceProviderChoice, PriceProviderChoiceError>> {
  return await commands.setPriceProviderChoice(chosen);
}

/** MKT-218 — a provider just chosen starts one fetch, under the launch's trigger (MKT-121). */
export async function fetchAllAssetPrices(): Promise<Result<null, FetchAllAssetPricesError>> {
  return await commands.fetchAllAssetPrices("Launch");
}

export async function configureScheduledFetch(
  enabled: boolean,
  triggerTime: string,
): Promise<Result<null, ScheduledFetchError>> {
  return await commands.configureScheduledFetch(enabled, triggerTime);
}

export async function getScheduledFetchStatus(): Promise<
  Result<ScheduledFetchStatus, ScheduledFetchError>
> {
  return await commands.getScheduledFetchStatus();
}

export async function inspectSyncFolder(
  folder: string,
): Promise<Result<SyncFolderState, PortfolioSyncError>> {
  return await commands.inspectSyncFolder(folder);
}

export async function enableSync(
  folder: string,
  passphrase: string,
  deviceName: string,
): Promise<Result<SyncStatusView, PortfolioSyncError>> {
  return await commands.enableSync(folder, passphrase, deviceName);
}

export async function startSyncOver(
  folder: string,
  passphrase: string,
  deviceName: string,
): Promise<Result<SyncStatusView, PortfolioSyncError>> {
  return await commands.startSyncOver(folder, passphrase, deviceName);
}

export async function leaveSync(): Promise<Result<null, SyncError>> {
  return await commands.leaveSync();
}

export async function syncNow(): Promise<Result<SyncReportView, PortfolioSyncError>> {
  return await commands.syncNow();
}

export async function pauseSync(): Promise<Result<SyncStatusView, SyncError>> {
  return await commands.pauseSync();
}

export async function resumeSync(): Promise<Result<SyncReportView, PortfolioSyncError>> {
  return await commands.resumeSync();
}

// SYN-064 — a sync announces itself once, by `SyncCompleted`; the returned function stops listening.
export async function onSyncCompleted(callback: () => void): Promise<() => void> {
  return events.event.listen((event) => {
    if (event.payload.type === "SyncCompleted") callback();
  });
}

export async function getSyncStatus(): Promise<Result<SyncStatusView, PortfolioSyncError>> {
  return await commands.getSyncStatus();
}

export async function renameSyncDevice(
  deviceName: string,
): Promise<Result<SyncStatusView, SyncError>> {
  return await commands.renameSyncDevice(deviceName);
}

export async function changeSyncFolder(
  folder: string,
): Promise<Result<SyncStatusView, PortfolioSyncError>> {
  return await commands.changeSyncFolder(folder);
}

export async function dismissConflictNotice(noticeId: string): Promise<Result<null, SyncError>> {
  return await commands.dismissConflictNotice(noticeId);
}

/**
 * D11 — the native folder picker only fills the folder field; the chosen path
 * is validated by `inspectSyncFolder` like a typed one. `null` when cancelled.
 */
export async function pickSyncFolder(): Promise<string | null> {
  return await open({ directory: true, multiple: false });
}

// #509 (the validated mock) — the folder an export is written into; `null` when the picker is closed.
export async function pickExportFolder(): Promise<string | null> {
  return await open({ directory: true, multiple: false });
}

// EXP-011 to EXP-016 — writes every account, asset, transaction and price into `folder`.
export async function exportPortfolio(
  format: ExportFormat,
  folder: string,
): Promise<Result<ExportReport, DataExportError>> {
  return await commands.exportPortfolio(format, folder);
}

// AGT-036 — the owner's setting, and whether this system has an agent connection.
export async function getAgentConnectionState(): Promise<AgentConnectionState> {
  return await commands.getAgentConnectionState();
}

// AGT-022 — the owner allows or stops allowing agents to connect.
export async function setAgentsAllowed(
  allowed: boolean,
): Promise<Result<AgentConnectionState, AgentConnectionError>> {
  return await commands.setAgentsAllowed(allowed);
}

// DEM-010 — opens the demo, read-only, in place of the user's portfolio.
export async function openDemo(): Promise<Result<null, DemoError>> {
  return await commands.openDemo();
}

export const settingsGateway = {
  configureScheduledFetch,
  getAgentConnectionState,
  setAgentsAllowed,
  getScheduledFetchStatus,
  inspectSyncFolder,
  enableSync,
  startSyncOver,
  leaveSync,
  syncNow,
  pauseSync,
  resumeSync,
  getSyncStatus,
  renameSyncDevice,
  changeSyncFolder,
  dismissConflictNotice,
  pickSyncFolder,
  pickExportFolder,
  exportPortfolio,
  openDemo,
};

// GPF-011 / FXR-127 — the reference currency, with every code it may be set to. Each feature
// wraps the commands it calls, since features never import each other (F26): the shell and
// currency gateways wrap this read and the rate backfill for their own callers.
export async function getReferenceCurrency(): Promise<Result<ReferenceCurrency, CurrencyError>> {
  return await commands.getReferenceCurrency();
}

// FXR-123/126 — chooses the reference currency.
export async function setReferenceCurrency(currency: string): Promise<Result<null, CurrencyError>> {
  return await commands.setReferenceCurrency(currency);
}

// ACC-041A / ACC-041E — the portfolio's country, with the countries it may be set to.
export async function getWrapperLists(): Promise<Result<WrapperLists, AccountError>> {
  return await commands.getWrapperLists();
}

// ACC-041A to ACC-041D — sets the portfolio's country.
export async function setPortfolioCountry(country: string): Promise<Result<null, CurrencyError>> {
  return await commands.setPortfolioCountry(country);
}

// FXR-015/112 — fetches the rate histories, the new reference currency's pairs included.
export async function backfillCurrencyRateHistory(): Promise<
  Result<number, RateHistoryBackfillError>
> {
  return await commands.backfillCurrencyRateHistory();
}
