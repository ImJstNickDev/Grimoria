import { campaignPath } from '../campaigns/api';
import type { EntryRef } from '../builder/api';
import { api } from '../ui/api';
import type { HitPointContext } from './hp-model';

export type RuntimeRest = 'short' | 'long';
export type ResourceRecovery = {rest: RuntimeRest; kind: 'full' | 'fixed'; amount?: number};
export type RuntimeResource = {
  id: string;
  key?: string | null;
  kind: 'spellSlot' | 'pactSlot' | 'custom' | 'hitDie';
  current: number;
  maximum: number;
  recoverable?: number;
  canSpend?: boolean;
  name: string;
  slotLevel?: number | null;
  reference?: EntryRef | null;
  recovery?: string | null;
  recoveries?: ResourceRecovery[];
  sources?: EntryRef[];
};
export type RuntimeFavorite = {
  id: string;
  kind: 'weapon' | 'cantrip' | 'trait';
  itemId?: string;
  reference?: EntryRef;
  name: string;
  attackBonus?: number;
  saveDc?: number;
  saveAbility?: string;
  damage: {formula: string; damageType: string}[];
};
export type RuntimeCapabilities = {
  spendResource: boolean;
  recoverResource: boolean;
  correctResource: boolean;
  convert: boolean;
  grantInspiration: boolean;
  spendInspiration: boolean;
  assignInspiration: boolean;
  setFavorite: boolean;
  activateAbility: boolean;
  endAbility: boolean;
};
type AbilityTurn = {encounterId: string; participantId: string; actionRevision: number};
export type RuntimeForm = {form: EntryRef; name: string; challenge?: number};
export type RuntimeTransformation = {
  reference: EntryRef; name: string; classLevel: number; learning: 'known' | 'seen';
  knownForms?: number | null; forms: RuntimeForm[]; maximumChallenge: number;
  offersTemporaryChoice: boolean; expectedTurn: AbilityTurn | null; activeEffectId?: string | null;
};
type AbilityTableEvent = 'twoHandedWeaponAttack';
export type RuntimeActivation = {
  reference: EntryRef;
  name: string;
  active: boolean;
  canActivate: boolean;
  canEnd: boolean;
  bonusAction: boolean;
  confirmBonusAction: boolean;
  confirmRequirements: boolean;
  blockedReason?: 'permission' | 'requirements' | 'missingStatistic' | 'resource' | 'combatTurn';
  cost?: {resourceId: string; amount: number};
  expectedTurn: AbilityTurn | null;
  durationRounds: number | null;
  endsOnTableEvent?: AbilityTableEvent;
  currentOption?: {key: string; reference: EntryRef; name: string; description?: string; icon?: string};
  contributions: {
    stat: 'armor.class' | 'movement.walk' | 'movement.all' | 'check.acrobatics' | 'save.concentration';
    operation: 'add' | 'advantage';
    value: number | null;
  }[];
};
export type RuntimeConversion = {
  source: EntryRef;
  fromResourceId: string;
  toResourceId: string;
  expectedTurn?: AbilityTurn;
} & ({id: 'slotToWildShape' | 'wildShapeToSlot' | 'slotToResource'} | {
  id: 'declared'; optionId: string;
  amounts: {spend: number; grant: number; increasesCapacity: boolean};
  frequency: 'unlimited' | 'onceOnOwnTurn' | 'oncePerLongRest';
  requiresTurnAttestation?: true;
});
export type DeclaredConversionRequest = Pick<RuntimeConversion, 'source' | 'fromResourceId' | 'toResourceId' | 'expectedTurn'> & {
  optionId: string; confirmTurn?: boolean;
};
export type RuntimeBonusRecovery = {
  source: EntryRef;
  name: string;
  resourceId: string;
  expended: boolean;
  canRearm: boolean;
  blockedReason?: 'expended' | 'full' | 'permission' | 'requirements' | 'combatTurn';
  expectedTurn: AbilityTurn | null;
  confirmBonusAction: boolean;
};
export type RuntimeView = HitPointContext & {
  resources: RuntimeResource[];
  portent: number[];
  d20Substitutions?: {source: EntryRef; name: string; results: number[]}[];
  preparedSpells: {class:EntryRef; prepared:EntryRef[]}[];
  temporaryProficiencies?: {reference: EntryRef; name: string}[];
  inspiration: {
    available: boolean; excess: boolean; source?: EntryRef;
    origin?: 'dungeonMaster' | 'resourceful' | 'assignment'; recipients: {id: string; name: string}[];
  };
  conversions: RuntimeConversion[];
  bonusRecoveries?: RuntimeBonusRecovery[];
  canResetConversion: boolean;
  canGrantResourceful: boolean;
  favorites: RuntimeFavorite[];
  eligibleFavorites: RuntimeFavorite[];
  activations: RuntimeActivation[];
  transformations?: RuntimeTransformation[];
  capabilities: RuntimeCapabilities;
};
export type RuntimeOperation =
  | {kind: 'spendResource' | 'recoverResource'; resourceId: string; amount: number}
  | {kind: 'correctResource'; resourceId: string; current: number; maximum: number}
  | {kind: 'setFavorite'; favoriteId: string; selected: boolean}
  | {kind: 'activateAbility'; reference: EntryRef; expectedTurn: AbilityTurn | null; confirmBonusAction: boolean; confirmRequirements: boolean}
  | {kind: 'recoverWithAbility'; source: EntryRef; expectedTurn: AbilityTurn | null; confirmBonusAction: boolean}
  | {kind: 'rearmRecovery'; source: EntryRef}
  | {kind: 'endAbility'; reference: EntryRef; event?: AbilityTableEvent}
  | {kind: 'convert'; conversionId: Exclude<RuntimeConversion['id'], 'declared'>; fromResourceId: string; confirmTurn?: true; expectedTurn?: AbilityTurn; source?: EntryRef}
  | {kind: 'convertResources'; conversion: DeclaredConversionRequest}
  | {kind: 'learnForms'; reference: EntryRef; forms: EntryRef[]}
  | {kind: 'activateForm'; input: {reference: EntryRef; selection: {form: EntryRef; temporaryChoice?: 'keep' | 'replace'};
      expectedTurn: AbilityTurn | null; confirmedAtTable: boolean; seen: boolean}}
  | {kind: 'leaveForm'; reference: EntryRef; expectedTurn: AbilityTurn | null; confirmedAtTable: boolean}
  | {kind: 'grantInspiration'; fromResourceful?: true}
  | {kind: 'spendInspiration' | 'discardInspirationExcess' | 'resetConversion'}
  | {kind: 'assignInspiration'; recipientId: string};
type RuntimeResult = {revision: number; commandId: string; eventId: string};

const runtimePath = (campaignId: string, characterId: string) =>
  `${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}/runtime`;

export function readRuntime(campaignId: string, characterId: string, signal: AbortSignal) {
  return api<RuntimeView>(runtimePath(campaignId, characterId), {signal});
}

export function searchRuntimeForms(campaign: string, character: string, reference: EntryRef, q: string, signal: AbortSignal) {
  return api<{forms: RuntimeForm[]}>(runtimePath(campaign, character) + '/forms', {
    method:'POST', body:{reference, q}, signal,
  });
}

export function applyRuntime(
  campaignId: string,
  characterId: string,
  context: HitPointContext,
  operation: RuntimeOperation,
  commandId: string,
  signal: AbortSignal,
) {
  return api<RuntimeResult>(runtimePath(campaignId, characterId), {
    method: 'POST',
    signal,
    body: {
      protocolVersion: 1, commandId, operation,
      expectedRevision: context.revision,
      expectedSessionId: context.sessionId,
      expectedMembershipEpoch: context.membershipEpoch,
    },
  });
}
