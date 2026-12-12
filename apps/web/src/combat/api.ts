import type { DamageType } from '../game/hp-model';
import { campaignPath } from '../campaigns/api';
import { ApiError, api, errorMessage } from '../ui/api';
import type { CombatView, CreatureAttackCircumstances, CreatureAttackMode, Encounter, LogEvent, PhysicalSaveOffer, TypedHitChoice } from './model';
import type { HitPointContext, HitPointPreview, PreparedOperation } from '../game/hp-model';

const combatPath = (campaignId: string) => `${campaignPath(campaignId)}/combat`;
export type Command = {
  protocolVersion: 1;
  commandId: string;
  expectedMembershipEpoch: string;
  expectedSessionId: string | null;
  expectedRevision: number;
  encounterId?: string;
  kind: string;
  payload: object;
};

export function readCombat(campaignId: string, signal: AbortSignal, activeOnly: boolean) {
  return api<CombatView>(combatPath(campaignId) + (activeOnly ? '?scope=active' : ''), { signal });
}

export function readEncounter(campaignId: string, encounterId: string, signal: AbortSignal) {
  return api<Encounter>(combatPath(campaignId) + '/' + encodeURIComponent(encounterId), { signal });
}

export type CombatSceneSource = {releaseId: string; entryId: string; revision: number};
export type CombatSceneContext = {source: CombatSceneSource; sourceName: string; encounterId: string};
export type SceneDisposition = 'enemy' | 'ally' | 'neutral';
type SceneQuantity =
  | {quantity: number; quantityDice?: never; quantityRange?: never}
  | {quantity?: never; quantityDice: {count: number; sides: number; bonus: number}; quantityRange: {min: number; max: number}};
type SceneBranch = {
  sceneId: string; branchId: string; disposition: SceneDisposition | null;
} & (
  | (SceneQuantity & {kind?: 'introduceVehicle'})
  | {kind: 'introduceCreatures'; slots: Record<string,SceneQuantity>; quantity?: never; quantityDice?: never; quantityRange?: never}
);
export type SceneBranchesView = {
  source: CombatSceneSource; encounterId: string; revision: number; branches: SceneBranch[];
};

export function readSceneBranches(campaignId: string, source: CombatSceneSource, signal: AbortSignal, encounterId?: string) {
  const encounter = encounterId ? '/' + encodeURIComponent(encounterId) : '';
  const query = new URLSearchParams({
    releaseId: source.releaseId, entryId: source.entryId, revision: String(source.revision),
  });
  return api<SceneBranchesView>(`${combatPath(campaignId)}${encounter}/scene-branches?${query}`, {signal});
}

type SummonSource = {
  characterId: string;
  name: string;
  rangeFeet: number;
  requiresVisibleSpace?: boolean;
  initiative: 'independent' | 'withController' | 'afterController';
};
export type SummonItem = SummonSource & {
  itemId: string;
  itemRevision: number;
  ready: boolean;
  provider?: {releaseId: string; entryId: string; revision: number} | null;
  holding?: 'held' | 'released' | 'unobserved' | null;
  dawnPending: boolean;
  dawnOccurrence: number | null;
  requiresProperty: boolean;
  propertyPresent: boolean;
};
export type SummonCast = SummonSource & {
  castId: string;
  castRevision: number;
  variantName?: string | null;
  sharedResistanceTypes?: Exclude<DamageType, 'generic'>[];
};
export type ParkedSummon = Pick<SummonSource, 'characterId' | 'name' | 'initiative'> & {
  summonId: string; remainingRounds: number | null; canDismiss: boolean; endsAtZero: boolean; endsOnDeath: boolean;
  objectForm?: boolean;
};

export function readSummons(campaignId: string, signal: AbortSignal) {
  return api<{ items: SummonItem[]; casts: SummonCast[]; parked?: ParkedSummon[] }>(`${combatPath(campaignId)}/summons`, { signal });
}

export function postCombat(campaignId: string, command: Command) {
  return api<{ id: string; revision: number }>(`${combatPath(campaignId)}/commands`, { method: 'POST', body: command });
}

export function readEncounterLog(campaignId: string, encounterId: string, offset: number, signal: AbortSignal) {
  return api<{ items: LogEvent[]; nextOffset?: number | null }>(
    `${combatPath(campaignId)}/${encodeURIComponent(encounterId)}/history?offset=${offset}`, { signal },
  );
}

export type SavePreviewSource = {actionId: string} | {reactionOpportunityId: string}
  | {sphereConcentrationId: string} | {sphereOpportunityId: string};

export function previewCombatSaves(campaignId: string, encounterId: string, participantId: string,
    source: SavePreviewSource, targetIds: string[], expectedRevision: number, signal: AbortSignal) {
  return api<{targets: {participantId: string; offer: PhysicalSaveOffer}[]}>(`${combatPath(campaignId)}/saving-throws/preview`, {
    method: 'POST', signal, body: {encounterId, participantId, ...source, targetIds, expectedRevision},
  });
}

export function previewCreatureHp(campaignId: string, encounterId: string, participantId: string, prepared: PreparedOperation, signal: AbortSignal,
    linked?: {attackRoll: {rollId: string; revision: number}; withinFiveFeet?: boolean; typedHitFeats: TypedHitChoice[]}) {
  return api<HitPointPreview>(`${combatPath(campaignId)}/preview`, {
    method: 'POST', signal, body: {
      protocolVersion: 1,
      expectedMembershipEpoch: prepared.membershipEpoch,
      expectedSessionId: prepared.sessionId,
      expectedRevision: prepared.revision,
      encounterId, kind: 'creatureHp',
      payload: { participantId, operation: prepared.operation, ...linked },
    },
  });
}

export function previewCreatureAttackMode(campaignId: string, encounterId: string, participantId: string,
    targetId: string, circumstances: CreatureAttackCircumstances, independentAttack: boolean,
    context: HitPointContext, signal: AbortSignal) {
  return api<CreatureAttackMode>(`${combatPath(campaignId)}/preview`, {
    method: 'POST', signal, body: {
      protocolVersion: 1, expectedMembershipEpoch: context.membershipEpoch, expectedSessionId: context.sessionId,
      expectedRevision: context.revision, encounterId, kind: 'creatureAttackMode',
      payload: {participantId, targetId, circumstances, independentAttack},
    },
  });
}

export function combatError(error: unknown, fallback: string) {
  if (error instanceof ApiError) {
    if (error.status === 409 && !error.detail) return 'L’incontro è cambiato. Controlla lo stato prima di confermare.';
    if ([400, 409, 422].includes(error.status) && error.detail) return error.detail;
  }
  return errorMessage(error, fallback);
}

export const uncertainCombatResult = (error: unknown) =>
  !(error instanceof ApiError) || error.status >= 500 || error.code === 'invalid_response';
