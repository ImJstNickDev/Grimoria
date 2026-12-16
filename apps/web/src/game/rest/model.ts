import type { EntryRef } from '../../builder/api';
import { referenceKey } from '../../builder/references.ts';
import type { DeclaredConversionRequest, RuntimeConversion, RuntimeRest } from '../runtime-api';
import { conversionKey, declaredConversionRequest, needsConversionAttestation } from '../runtime/conversions.ts';
import type { ReductionTarget } from '../effects-api';
import type { HitPointContext, HitPointValues } from '../hp-model';

export type RestKind = RuntimeRest;
export type Requirement = {code: string; message: string; canOverride: boolean};
export type Participant = {
  characterId: string; name: string; revision: number;
  needsExhaustionRecoveryConfirmation?: boolean; exhaustionRecoveryBlocked?: boolean;
  dailySlotRecoveryUsed?: boolean;
  restSongDie?: number; restSongBeneficiary?: boolean;
  reductionConfirmations?: {effectId:string; name:string}[];
} & Record<RestKind, Requirement[]>;
export type Selection = {
  characterId: string; expectedRevision: number; overrideReason?: string;
  exhaustionRecoveryConfirmed?: boolean; newGameDay?: boolean;
  restSongPerformerId?: string;
  confirmedReductions?: string[];
};
export type Roster = Omit<HitPointContext, 'revision'> & {
  participants: Participant[]; attestations: Record<RestKind, string[]>;
};
export const restName = {short: 'Riposo breve', long: 'Riposo lungo'};
export type Balance = {resourceId: string; current: number; maximum: number};
type Die = Balance & {faces: number};
export type PreparedSpell = {reference: EntryRef; name:string; spellLevel:number};
export type PreparationClass = {
  class: EntryRef;
  name: string;
  capacity: number;
  limit?: number;
  prepared: PreparedSpell[];
  candidates: PreparedSpell[];
  alwaysPrepared: PreparedSpell[];
};
export type PreparationChange = {class:EntryRef; prepared:EntryRef[]};
export type RestChoiceIcon = 'leaf' | 'snowflake' | 'sprout' | 'sun';
export type RestChoiceOption = {key: string; reference: EntryRef; name: string; description?: string; icon?: RestChoiceIcon};
export type RestProficiency = {reference: EntryRef; name: string};
type ReplaceableProficiency = RestProficiency & {category: 'skill' | 'tool'};
export type RestChoicePlan = {
  source: EntryRef; feature: EntryRef; name: string; current: string | null; minimumLevel: number;
  options: RestChoiceOption[]; proficiencyCount: number; candidates: RestProficiency[];
};
type SlotRecoveryPlan = {
  source: EntryRef; name: string; cadence: 'gameDay' | 'longRest';
  attestation?: 'studiedSpellbook' | 'meditated';
  budget: number; slots: {resourceId: string; level: number; recoverable: number}[];
};
export type Choice =
  | {kind: 'spendHitDice'; constitutionModifier: number; dice: Die[]; songFaces?: number}
  | {kind: 'restSong'; faces: number}
  | {kind: 'recoverHitDice'; limit: number; dice: Die[]}
  | {kind: 'convertWildShape' | 'convertResources'; conversions: RuntimeConversion[]}
  | {kind: 'grantResourceful'; source:EntryRef}
  | {kind: 'meditateForKi'; source:EntryRef; resourceId:string; amount:number}
  | {kind: 'recoverSorceryPoints'; source:EntryRef; resourceId:string; limit:number}
  | {kind: 'recoverSpellSlots'; plan: SlotRecoveryPlan}
  | {kind: 'recordPortent'; count: number; source: EntryRef}
  | {kind: 'recordD20Substitution'; count: number; source: EntryRef; name: string}
  | {kind: 'restChoice'; plan: RestChoicePlan}
  | {kind: 'replaceRestProficiency'; plan: {
    source: EntryRef; group: string; name: string;
    current: ReplaceableProficiency; candidates: ReplaceableProficiency[];
  }}
  | {kind: 'prepareSpells'; classes:PreparationClass[]}
  | {kind: 'acknowledgePreparation'; sources: {reference: EntryRef; limit?: number}[]};
export type Resolution =
  | {kind: 'restChoice'; confirmed: boolean; option: string | null; proficiencies: EntryRef[]}
  | {kind: 'replaceRestProficiency'; selected: EntryRef}
  | {kind: 'prepareSpells'; changes:PreparationChange[]}
  | {kind: 'skip' | 'acknowledgePreparation' | 'meditateForKi' | 'grantResourceful'}
  | {kind: 'spendHitDice'; rolls: {resourceId: string; result: number}[]}
  | {kind: 'restSong'; result: number}
  | {kind: 'recoverHitDice'; allocations: {resourceId: string; amount: number}[]}
  | {kind: 'convertWildShape'; conversionId: string; fromResourceId: string; confirmTurn: boolean; expectedTurn?: RuntimeConversion['expectedTurn']}
  | {kind: 'convertResources'; conversion: DeclaredConversionRequest}
  | {kind: 'recoverSorceryPoints'; amount:number}
  | {kind: 'recoverSpellSlots'; allocations: {resourceId: string; amount: number}[]; confirmed: boolean}
  | {kind: 'recordPortent' | 'recordD20Substitution'; results: number[]};
export const choiceName: Record<Choice['kind'], string> = {
  spendHitDice: 'Tirare i Dadi Vita',
  restSong: 'Canto del Riposo',
  recoverHitDice: 'Recuperare Dadi Vita',
  convertWildShape: 'Conversione di Forma Selvatica',
  convertResources: 'Conversione di risorse',
  grantResourceful: 'Intraprendente',
  meditateForKi: 'Meditazione per il Ki',
  recoverSorceryPoints: 'Recuperare Punti Stregoneria',
  recoverSpellSlots: 'Recuperare slot incantesimo',
  recordPortent: 'Portento',
  recordD20Substitution: 'Registrare i d20',
  restChoice: 'Scelta di riposo',
  replaceRestProficiency: 'Sostituire una competenza',
  prepareSpells: 'Preparare gli incantesimi',
  acknowledgePreparation: 'Preparazione degli incantesimi',
};
export type Delta = {
  resources?: Balance[]; hitPoints?: HitPointValues; wildShapeToSlotUsed?: boolean;
  inspiration?: {available: boolean; excess: boolean}; portent?: number[]; exhaustionLevel?: number;
  restChoices?: {source: EntryRef; option: EntryRef | null; proficiencyCount: number}[];
  restReductions?: {effectId:string; source:EntryRef; target:ReductionTarget; amount:number}[];
  usedResourceRecoveries?: EntryRef[];
};
export type Changes = {before: Delta; after: Delta};
export type Preview = {changes: Changes; choices: Choice[]};
export type DeclaredRest = {
  restId: string; kind: RestKind; declaredAt: string; overrideReason?: string; changes: Changes;
  choices: {id: string; choice: Choice | null; canResolve: boolean; canSkip: boolean}[];
};
export type CharacterRests = HitPointContext & Record<RestKind, Preview> & {
  pending: DeclaredRest[]; requirements: Record<RestKind, Requirement[]>; attestations: Record<RestKind, string[]>;
};

export function declarationParticipants(
  roster: Participant[], kind: RestKind, selected: string[], reasons: Record<string,string>, tableOverride = '',
) {
  const members: Selection[] = [];
  for (const row of roster.filter(row => selected.includes(row.characterId))) {
    const requirements = row[kind];
    if (requirements.some(rule => !rule.canOverride)) return null;
    const selection: Selection = {characterId: row.characterId, expectedRevision: row.revision};
    if (requirements.length || tableOverride.trim()) {
      const reason = tableOverride.trim() || reasons[row.characterId]?.trim();
      if (!reason) return null;
      selection.overrideReason = reason;
    }
    members.push(selection);
  }
  return members.length ? members : null;
}

export function physicalRolls(text: string, faces: number, maximum: number) {
  if (!text.trim()) return [];
  const tokens = text.trim().split(/[\s,]+/u);
  const values = tokens.map(Number);
  if (tokens.length > maximum || tokens.some(token => !/^\d+$/u.test(token))
    || values.some(result => result < 1 || result > faces)) return null;
  return values;
}

export function choiceResolution(choice: Choice, fields: Record<string,string>, confirmed = false): Resolution | null {
  switch (choice.kind) {
    case 'spendHitDice': {
      const rolls = [];
      for (const die of choice.dice) {
        const results = physicalRolls(fields[die.resourceId] ?? '', die.faces, die.current);
        if (!results) return null;
        for (const result of results) rolls.push({resourceId:die.resourceId, result});
      }
      return rolls.length ? {kind:choice.kind, rolls} : null;
    }
    case 'restSong': {
      const results = physicalRolls(fields.song ?? '', choice.faces, 1);
      return results?.length === 1 ? {kind: choice.kind, result: results[0]} : null;
    }
    case 'recoverHitDice': {
      const allocations = [];
      let total = 0;
      for (const die of choice.dice) {
        const amount = Number(fields[die.resourceId] ?? 0);
        if (!Number.isInteger(amount) || amount < 0 || amount > die.maximum - die.current) return null;
        if (amount) allocations.push({resourceId:die.resourceId, amount});
        total += amount;
      }
      return total && total <= choice.limit ? {kind:choice.kind, allocations} : null;
    }
    case 'recoverSorceryPoints': {
      const amount = Number(fields.amount);
      return Number.isInteger(amount) && amount >= 1 && amount <= choice.limit ? {kind:choice.kind,amount} : null;
    }
    case 'recoverSpellSlots': {
      if (choice.plan.attestation && !confirmed) return null;
      const allocations = [];
      let total = 0;
      for (const slot of choice.plan.slots) {
        const amount = Number(fields[slot.resourceId] ?? 0);
        if (!Number.isInteger(amount) || amount < 0 || amount > slot.recoverable) return null;
        if (amount) allocations.push({resourceId: slot.resourceId, amount});
        total += amount * slot.level;
      }
      return total && total <= choice.plan.budget ? {kind: choice.kind, allocations, confirmed} : null;
    }
    case 'recordPortent':
    case 'recordD20Substitution': {
      const results = physicalRolls(fields.portent ?? '', 20, choice.count);
      return results?.length === choice.count ? {kind:choice.kind, results} : null;
    }
    case 'convertWildShape':
    case 'convertResources': {
      const option = choice.conversions.find(c => (choice.kind === 'convertResources' ? conversionKey(c) : c.fromResourceId) === fields.from);
      if (!option || (needsConversionAttestation(option) && !confirmed)) return null;
      if (option.id === 'declared') return {kind:'convertResources', conversion:declaredConversionRequest(option,confirmed)};
      return {kind:'convertWildShape', conversionId:option.id, fromResourceId:option.fromResourceId,
        confirmTurn:!option.expectedTurn && confirmed, ...(option.expectedTurn ? {expectedTurn:option.expectedTurn} : {})};
    }
    case 'restChoice': {
      if (!confirmed) return null;
      const option = fields.restOption || choice.plan.current;
      if (option && !choice.plan.options.some(row => row.key === option)) return null;
      const selected = Array.from({length: choice.plan.proficiencyCount}, (_, index) => fields[`training-${index}`])
        .filter(Boolean);
      if (selected.length !== 0 && selected.length !== choice.plan.proficiencyCount) return null;
      const references = new Map(choice.plan.candidates.map(item => [referenceKey(item.reference), item.reference]));
      const proficiencies = selected.flatMap(key => references.get(key) ?? []);
      if (proficiencies.length !== selected.length || new Set(selected).size !== selected.length) return null;
      return {kind: choice.kind, confirmed, option, proficiencies};
    }
    case 'replaceRestProficiency': {
      const selected = choice.plan.candidates.find(row => referenceKey(row.reference) === fields.replacement);
      return selected ? {kind: choice.kind, selected: selected.reference} : null;
    }
    case 'prepareSpells': return null;
    case 'grantResourceful':
    case 'meditateForKi':
    case 'acknowledgePreparation': return {kind:choice.kind};
  }
}

export function validPreparation(previous: string[], selected: string[], capacity: number, limit?: number) {
  if (selected.length !== capacity || new Set(selected).size !== selected.length) return false;
  if (limit == null) return true;
  return selected.filter(key => !previous.includes(key)).length <= limit
    && previous.filter(key => !selected.includes(key)).length <= limit;
}
