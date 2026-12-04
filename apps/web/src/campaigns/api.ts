import { api, ApiError } from '../ui/api';

export type CampaignRole = 'dm' | 'player';
export type LiveSession = { id: string; startedAt: string };
export type Campaign = {
  id: string;
  name: string;
  role: CampaignRole;
  isOwner: boolean;
  capabilities: {
    invitePlayers: boolean;
    inviteDungeonMasters: boolean;
    revokeMembers: boolean;
    manageLiveSession: boolean;
  };
  liveSession: LiveSession | null;
};
export type Invite = {
  id: string;
  role: CampaignRole;
  maxUses: number;
  uses: number;
  expiresAt: string;
  revoked: boolean;
};
export type Member = { accountId: string; name: string; role: CampaignRole; isOwner: boolean };
export type Person = {
  accountId: string;
  role: CampaignRole;
  displayName: string;
  accountName?: string;
  activeCharacterId?: string;
  characterName?: string;
  characterClasses?: string[];
  characterLevel?: number;
  characterIllustrationUrl?: string;
  characterIllustrationFocus?: [number, number];
  revealTargetId?: string;
};
export type People = { viewerAccountId: string; activeCharacterId: string | null; people: Person[] };
export type Character = { id: string; accountId: string; name: string; status: 'inactive' | 'active' | 'archived'; sheetBacked?: boolean };
export type Identity = { mode: 'account' | 'character' | 'alias'; alias: string | null };
export type AuditEntry = {
  id: string;
  actorId: string;
  campaignId: string | null;
  action: string;
  subjectId: string;
  occurredAt: string;
};

export const roleLabel = (role: CampaignRole) => role === 'dm' ? 'Il Dungeon Master' : 'Giocatore';
export const campaignPath = (campaignId: string) => `/campaigns/${encodeURIComponent(campaignId)}`;
export const campaignDate = new Intl.DateTimeFormat('it-IT', {dateStyle: 'medium', timeStyle: 'short'});

export function getCampaigns(signal?: AbortSignal) {
  return api<{campaigns: Campaign[]}>('/campaigns', {signal});
}

export function errorStatus(error: unknown) {
  return error instanceof ApiError ? error.status : undefined;
}

export { errorMessage as campaignError } from '../ui/api';
