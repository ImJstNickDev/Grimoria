import { campaignPath } from '../campaigns/api';
import type { Ability, EntryRef } from '../builder/api';
import { api } from '../ui/api';
import type { DamageType, DefenseKind, HitPointContext } from './hp-model';

export type ReductionTarget = 'hpMaximum' | 'str' | 'dex' | 'con' | 'int' | 'wis' | 'cha';
export type ReductionProfile = {
  version: 1;
  stat: ReductionTarget;
  restoration: 'shortOrLong' | 'long' | 'longOutsideSource' | 'longAfterSourceCondition' | 'sourceConditionEnds' | 'manual';
  minimum?: number;
  minimumAmount?: number;
  maximumAmount?: number;
  blockingCondition?: string;
  blockingEffect?: {target: string};
};

export type DeclaredEffectModifier =
  | {kind: 'armorClass' | 'initiative' | 'walk'; amount: number}
  | {kind: 'restReduction'; amount: number; causeEffectId?: string; profile?: ReductionProfile}
  | {kind: DefenseKind; damageType: Exclude<DamageType, 'generic'> | null};
export type EffectModifier = DeclaredEffectModifier
  | {kind: 'armorFloor' | 'speedCap' | 'speed' | 'speedFactor'; amount: number}
  | {kind: 'advantage'; scope: 'initiative'}
  | {kind: 'savingThrowAdvantage'; ability: Ability}
  | {kind: 'disadvantage'; scope: 'abilityCheck' | 'attack' | 'dexteritySave' | 'initiative'};

export type EffectDuration = {
  status: 'counting' | 'suspended';
  anchor: 'activatorReturn' | 'turnStart' | 'turnEnd';
  roundsRemaining: number;
};
export type ExhaustionCause = 'dehydration' | 'malnutrition' | 'suffocation';
export type ExhaustionExposure = ExhaustionCause | 'halfWater' | 'limitedFood';
export type ExhaustionCauses = Partial<Record<ExhaustionCause, {levels: number; locked: boolean; lockedLevels?: number}>>;

export type EffectInput = {
  name: string;
  description: string;
  reference?: EntryRef;
  concentration: boolean;
  concentrationId?: string;
  exhaustionLevel?: number;
  wholeTargetInside?: boolean;
  modifiers: DeclaredEffectModifier[];
};
export type RuntimeEffect = Omit<EffectInput, 'reference' | 'modifiers'> & {
  id: string;
  reference: EntryRef | null;
  source: string | null;
  modifiers: EffectModifier[];
  declaredModifiers: DeclaredEffectModifier[];
  qualified: boolean;
  itemCurse?: boolean;
  summonResistance?: boolean;
  qualifiedContributionSuppressed: boolean;
  magicallySuppressed?: boolean;
  suppressible?: boolean;
  antimagicAreaImmune?: boolean;
  suppressingSources?: string[];
  duration?: EffectDuration;
  endOnRest?: 'shortOrLong' | 'long';
  dependsOnConcentration?: boolean;
  edition?: '2014' | '2024';
  exhaustionCauses?: ExhaustionCauses;
  condition?: string | null;
  endOnSave?: {ability: 'str' | 'dex' | 'con' | 'int' | 'wis' | 'cha'; when: 'endOfTargetTurn'; available: boolean; opportunityId?: string};
  physicalRollBonus?: {scopes: ('attack' | 'save' | 'abilityCheck' | 'concentration')[]; count: number; sides: number; sign: 'add' | 'subtract'; consume?: 'nextEligibleRoll'};
};
export type Concentration = {
  id: string; title: string; reference?: EntryRef; edition: '2014' | '2024'; canEnd: boolean; duration?: EffectDuration;
  formCompletion?: {amount: number; unit: 'round' | 'minute' | 'hour' | 'day' | 'week'; rounds: number};
};
type FormTurn = {encounterId: string; participantId: string; actionRevision: number};
type FormExit = {effectId: string; expectedTurn: FormTurn | null; available: boolean};
export type ConcentrationTarget = {id: string; title: string; characterId: string; characterName: string};
export type ExhaustionSource = {reference: EntryRef; title: string; edition: '2014' | '2024'};
export type SuppressionOrigin = 'ordinarySpell' | 'artifactOrDeitySpell' | 'ordinaryMagic' | 'artifactOrDeityMagic';
export type SuppressionIntersection = 'ongoing' | 'area';
export type SuppressionSource = {id: string; casterId: string | null; casterName: string; title: string; suppressesSummons: boolean};
export type SuppressionItem = {id: string; name: string | null; sources: string[] | null};
export type SuppressionTarget = {kind: 'character' | 'creature' | 'summon'} | {kind: 'item'; itemId: string}
  | {kind: 'effect'; effectId: string; origin?: SuppressionOrigin; intersection?: SuppressionIntersection};
export type SetSuppression = {kind: 'setSuppression'; sourceId: string; target: SuppressionTarget; enabled: boolean};
export type EffectView = HitPointContext & {
  canManage: boolean; effects: RuntimeEffect[]; concentration?: Concentration | null;
  canRequestConcentrationCheck?: boolean;
  formExit?: FormExit;
  canResolveExhaustion?: boolean;
  concentrationTargets?: ConcentrationTarget[]; exhaustionSources?: ExhaustionSource[];
  magicBlocked?: boolean; magicActionBlocked?: boolean;
  suppressionSources?: SuppressionSource[]; suppressingZones?: string[]; suppressibleItems?: SuppressionItem[];
};
export type EffectOperation =
  | {kind: 'apply'; effect: EffectInput}
  | {kind: 'correct'; effectId: string; effect: EffectInput}
  | {kind: 'end'; effectId: string}
  | {kind: 'endForm'; effectId: string; expectedTurn: FormTurn | null; confirmedAtTable: boolean}
  | {kind: 'liftItemCurse'; effectId: string; reason: string}
  | {kind: 'endConcentration' | 'resumeConcentration'; concentrationId: string}
  | {kind: 'completeFormConcentration'; concentrationId: string; maintainedRounds: number; confirmedAtTable: boolean}
  | {kind: 'recordExhaustionCause'; effectId?: string; reference?: EntryRef; exposure: ExhaustionExposure; total?: number}
  | {kind: 'resolveExhaustionCause'; effectId: string; cause: ExhaustionCause}
  | {kind: 'requestConcentrationCheck'; concentrationId: string; dc: number; circumstance: string}
  | SetSuppression;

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

export function requestEffectSave(campaignId: string, characterId: string, context: HitPointContext,
    effect: RuntimeEffect, dc: number, commandId: string, signal: AbortSignal) {
  return api<{id: string}>(`${campaignPath(campaignId)}/narrative/rolls`, {
    method: 'POST', signal, body: {
      protocolVersion: 1, commandId, expectedSessionId: context.sessionId,
      expectedMembershipEpoch: context.membershipEpoch, recipients: [characterId],
      kind: 'save', stat: effect.endOnSave?.ability, label: 'Tiro salvezza per terminare un effetto',
      mode: 'normal', dc, endEffectId: effect.id, effectSaveWindowId: effect.endOnSave?.opportunityId,
    },
  });
}
