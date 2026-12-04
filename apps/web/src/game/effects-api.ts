import { campaignPath } from '../campaigns/api';
import type { EntryRef } from '../builder/api';
import { api } from '../ui/api';
import type { DamageType, DefenseKind, HitPointContext } from './hp-model';

export type DeclaredEffectModifier =
  | {kind: 'armorClass' | 'initiative' | 'walk'; amount: number}
  | {kind: DefenseKind; damageType: Exclude<DamageType, 'generic'> | null};
export type EffectModifier = DeclaredEffectModifier | {kind: 'speedCap' | 'speed' | 'speedFactor'; amount: number};

export type EffectDuration = {
  status: 'counting' | 'suspended';
  anchor: 'activatorReturn' | 'turnStart' | 'turnEnd';
  roundsRemaining: number;
};

export type EffectInput = {
  name: string;
  description: string;
  reference?: EntryRef;
  concentration: boolean;
  modifiers: DeclaredEffectModifier[];
};
export type RuntimeEffect = Omit<EffectInput, 'reference' | 'modifiers'> & {
  id: string;
  reference: EntryRef | null;
  source: string | null;
  modifiers: EffectModifier[];
  declaredModifiers: DeclaredEffectModifier[];
  qualified: boolean;
  qualifiedContributionSuppressed: boolean;
  duration?: EffectDuration;
};
export type EffectView = HitPointContext & {canManage: boolean; effects: RuntimeEffect[]};
export type EffectOperation =
  | {kind: 'apply'; effect: EffectInput}
  | {kind: 'correct'; effectId: string; effect: EffectInput}
  | {kind: 'end'; effectId: string};

const path = (campaignId: string, characterId: string) =>
  `${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}/effects`;

export function readEffects(campaignId: string, characterId: string, signal: AbortSignal) {
  return api<EffectView>(path(campaignId, characterId), {signal});
}

export function changeEffects(campaignId: string, characterId: string, context: HitPointContext, operation: EffectOperation, commandId: string, signal: AbortSignal) {
  return api<{revision: number; commandId: string; eventId: string}>(path(campaignId, characterId), {
    method: 'POST', signal, body: {
      protocolVersion: 1, commandId, expectedRevision: context.revision,
      expectedSessionId: context.sessionId, expectedMembershipEpoch: context.membershipEpoch, operation,
    },
  });
}
