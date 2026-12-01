import type { CampaignRole, Identity } from './api';

export type CharacterDraft = {name: string; owner: string; writing: boolean};
export type IdentityDraft = Identity & {dirty: boolean; writing: boolean};
export type InviteDraft = {
  role: CampaignRole | '';
  maxUses: number | undefined;
  expiresInHours: number | undefined;
  writing: boolean;
};

export function newCharacterDraft(): CharacterDraft {
  return {name: '', owner: '', writing: false};
}

export function newIdentityDraft(): IdentityDraft {
  return {mode: 'account', alias: null, dirty: false, writing: false};
}

export function newInviteDraft(): InviteDraft {
  return {role: '', maxUses: 1, expiresInHours: 168, writing: false};
}

export function characterDraftPending(draft: CharacterDraft) {
  return draft.writing || draft.name.length > 0 || draft.owner !== '';
}

export function inviteDraftPending(draft: InviteDraft) {
  return draft.writing || draft.role !== '' || draft.maxUses !== 1 || draft.expiresInHours !== 168;
}
