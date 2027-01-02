import {
  type ArchiveAssetError,
  type Asset,
  type AssetError,
  type AssetListings,
  type AssetListLine,
  type AssetLookupResult,
  type CreateAssetDTO,
  commands,
  type Event,
  type Exchange,
  events,
  type LookupMode,
  type Result,
  type UpdateAssetDTO,
  type UpdateAssetError,
  type WebLookupError,
} from "../../bindings";

/**
 * Gateway for Asset-related backend communication.
 * Centralizes all Tauri command calls for the Asset feature.
 */
export const assetGateway = {
  async getAssets(): Promise<Result<Asset[], AssetError>> {
    return await commands.getAssets();
  },

  async getAssetsWithArchived(): Promise<Result<Asset[], AssetError>> {
    return await commands.getAssetsWithArchived();
  },

  async createAsset(dto: CreateAssetDTO): Promise<Result<Asset, AssetError>> {
    return await commands.addAsset(dto);
  },

  async updateAsset(dto: UpdateAssetDTO): Promise<Result<Asset, UpdateAssetError>> {
    return await commands.updateAsset(dto);
  },

  async archiveAsset(id: string): Promise<Result<null, ArchiveAssetError>> {
    return await commands.archiveAsset(id);
  },

  async unarchiveAsset(id: string): Promise<Result<null, AssetError>> {
    return await commands.unarchiveAsset(id);
  },

  async lookupAsset(
    query: string,
    mode: LookupMode,
  ): Promise<Result<AssetLookupResult[], WebLookupError>> {
    return await commands.lookupAsset(query, mode);
  },

  /** AST-045 — the last price of every asset and what the accounts of the profile in use hold. */
  async getAssetList(): Promise<Result<AssetListLine[], AssetError>> {
    return await commands.getAssetList();
  },

  /** What changed in the core, by its type. */
  async subscribeToEvents(callback: (type: Event["type"]) => void): Promise<() => void> {
    return await events.event.listen((event) => callback(event.payload.type));
  },

  /** AST-039 — the other listings of every listed asset whose instrument is held more than once. */
  async getOtherListings(): Promise<Result<AssetListings[], AssetError>> {
    return await commands.getOtherListings();
  },

  /** AST-038 — the reference the core proposes for a custom asset from its name. */
  async proposeAssetReference(name: string): Promise<string> {
    return await commands.proposeAssetReference(name);
  },

  async getSupportedExchanges(): Promise<Exchange[]> {
    return await commands.getSupportedExchanges();
  },
};
