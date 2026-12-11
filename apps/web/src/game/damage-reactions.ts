import { campaignPath } from '../campaigns/api';
import type { EntryRef } from '../builder/api';
import { api } from '../ui/api';
import type { DamageType, HitPointResult, PreparedOperation } from './hp-model';

export type ReactionTarget = { campaignId: string; characterId: string };
export type ReactionOption = {
  source: EntryRef;
  title: string;
  trigger: 'hit' | 'visibleHit' | 'rangedWeaponHit';
  physicalDieSides: number | null;
  damageTypes: DamageType[];
};
export type PendingReaction = {
  id: string;
  revision: number;
  title: string;
  physicalDieSides: number | null;
  expiresAt: string;
};
export type ReactionView = { options: ReactionOption[]; pending: PendingReaction | null };
export type ReactionAction = 'accept' | 'decline' | 'cancel';

const endpoint = ({campaignId, characterId}: ReactionTarget) =>
  `${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}/hp/reactions`;

export function listDamageReactions(target: ReactionTarget, signal: AbortSignal) {
  return api<ReactionView>(endpoint(target), {signal});
}

export function offerDamageReaction(target: ReactionTarget, input: PreparedOperation, option: ReactionOption,
    context: {attackHit: boolean; attackerVisible: boolean; rangedWeapon: boolean}, commandId: string) {
  return api<PendingReaction>(endpoint(target), {
    method: 'POST',
    body: {protocolVersion: 1, commandId, expectedRevision: input.revision, expectedSessionId: input.sessionId,
      expectedMembershipEpoch: input.membershipEpoch, operation: input.operation, source: option.source, context},
  });
}

export function resolveDamageReaction(target: ReactionTarget, request: PendingReaction, membershipEpoch: string,
    action: ReactionAction, physicalRoll: number | undefined, commandId: string) {
  return api<{
    status: 'accepted' | 'declined' | 'cancelled';
    damage?: HitPointResult;
    reaction?: { negated: boolean; followUp: 'redirect' | 'catch' | null };
  }>(`${endpoint(target)}/${encodeURIComponent(request.id)}`, {
    method: 'PUT',
    body: {protocolVersion: 1, commandId, expectedRevision: request.revision,
      expectedMembershipEpoch: membershipEpoch, action, physicalRoll},
  });
}
