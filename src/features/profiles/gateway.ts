import {
  commands,
  type Event,
  events,
  type Profile,
  type ProfileError,
  type ProfileList,
  type ProfileOverview,
  type ProfileOverviewError,
  type Result,
} from "@/bindings";

/**
 * Gateway for the profiles (PFL): the only file of this feature calling `commands.*` (F3).
 */
export const profileGateway = {
  // PFL-023 / PFL-012 — every profile with its account count, and the profile in use.
  async listProfiles(): Promise<Result<ProfileList, ProfileError>> {
    return await commands.listProfiles();
  },

  // PFL-055 — every profile with its own figures, never added across profiles.
  async getProfileOverview(): Promise<Result<ProfileOverview, ProfileOverviewError>> {
    return await commands.getProfileOverview();
  },

  // PFL-032 — makes an existing profile the profile in use.
  async setProfileInUse(profileId: string): Promise<Result<null, ProfileError>> {
    return await commands.setProfileInUse(profileId);
  },

  // PFL-020 — a new profile.
  async createProfile(name: string): Promise<Result<Profile, ProfileError>> {
    return await commands.createProfile(name);
  },

  // PFL-030 — a profile renamed, the default one included.
  async renameProfile(profileId: string, name: string): Promise<Result<Profile, ProfileError>> {
    return await commands.renameProfile(profileId, name);
  },

  // PFL-040 — a profile holding no account removed.
  async removeProfile(profileId: string): Promise<Result<null, ProfileError>> {
    return await commands.removeProfile(profileId);
  },

  // AGT-100D — the AI agents another profile in use would disconnect, by name.
  async connectedAgents(): Promise<string[]> {
    const state = await commands.getAgentConnectionState();
    return state.sessions.map((session) => session.client);
  },

  async subscribeToEvents(callback: (type: Event["type"]) => void): Promise<() => void> {
    return events.event.listen((event) => {
      callback(event.payload.type);
    });
  },
};
