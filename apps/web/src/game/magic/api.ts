import type { EntryRef } from '../../builder/api';
import { campaignPath } from '../../campaigns/api';
import { api } from '../../ui/api';
import type { HitPointContext } from '../hp-model';

export type CastMode = 'cantrip' | 'ritual' | 'slot' | 'pact' | 'resource' | 'item' | 'dmException';
export type CastTarget =
  | {kind: 'self'}
  | {kind: 'person' | 'creature'; id: string}
  | {kind: 'description' | 'area'; text: string};

export type VisibleTarget = {kind: 'person' | 'creature'; id: string; name: string};
type ResultTarget = {kind: CastTarget['kind']; id?: string; name: string};
type Turn = {encounterId: string; participantId: string; actionRevision: number};
type Component = {
  description?: string;
  cost?: {amount: number; currency: string};
  quantity?: number;
  consumed?: boolean;
  optionalConsumption?: boolean;
};

export type SpellComponents = {verbal?: boolean; somatic?: boolean; material?: Component | null};
export type MagicRoll = {kind: 'damage' | 'healing'; count: number; sides: number; bonus: number};
export type MagicTime = {amount?: number; unit?: string; kind?: string};

export type CastOption = {
  spell: EntryRef; spellName: string; source: EntryRef; sourceName: string; mode: CastMode; level: number;
  edition: '2014' | '2024'; resourceId: string | null; itemId: string | null;
  cost: number; consumeItem: boolean; remaining: number | null; available: boolean;
  ability: string | null; saveDc: number | null; attackBonus: number | null; formula: MagicRoll | null;
  castingTime: MagicTime; duration: MagicTime; range: {kind?: string; feet?: number};
  compatibleMetamagic?: EntryRef[];
  targetLimit?: {kind: 'recipients' | 'projectiles'; maximum: number};
  concentration: boolean; components: SpellComponents; focuses: {id: string; name: string}[];
};

export type Metamagic = {
  reference: EntryRef; name: string; kind: 'distant' | 'extended' | 'quickened' | 'subtle';
  edition: '2014' | '2024'; resourceId: string; points: number; current: number;
};

export type Attestations = {voice: boolean; hands: boolean; material: boolean; ritualTime: boolean; tableTurn: boolean};

export type CastSelection = {
  spell: EntryRef; source: EntryRef; mode: CastMode; level: number;
  resourceId: string | null; itemId: string | null;
  targets: CastTarget[]; allocations?: number[]; focusId?: string; materialId?: string; consumeOptionalMaterial?: boolean;
  attestations: Attestations; metamagic: EntryRef[]; turnPool?: string; recordedAction?: string; reactionId?: string; exceptionReason?: string;
};

export type CastContext = HitPointContext & {
  expectedTurn: Turn | null;
  concentrationId: string | null;
};

export type CastOptions = CastContext & {
  canCast: boolean; options: CastOption[]; targets: VisibleTarget[];
  materials: {id: string; name: string; quantity: number}[]; metamagic: Metamagic[];
};

export type CastPreview = {
  option: CastOption;
  targets: ResultTarget[];
  allocations?: number[];
  metamagic: Metamagic | null;
  missing: string[];
  ready: boolean;
  payment: {pool?: string; available?: boolean; recorded?: string | null; recordedOptions?: {id: string; name?: string}[]} | null;
  materialCost: {id: string; quantity: number} | null;
  expectedTurn: Turn | null;
  concentrationId: string | null;
  replacesConcentration: boolean;
  revision: number;
};

export type CastResultKind = 'damage' | 'healing' | 'attackTotal' | 'saveTotal' | 'quantity';
export type CastResultEntry = {total: number; kind?: CastResultKind | null; targetIndex?: number | null};
export type CastResult = CastResultEntry & {entries?: CastResultEntry[]};

export type CastRecord = {
  id: string;
  intentRevision: number;
  characterId: string;
  characterName: string;
  status: 'prepared' | 'announced' | 'confirmed' | 'resolved' | 'cancelled' | 'interrupted';
  selection: CastSelection;
  preview: CastPreview;
  result: CastResult | null;
};

export type MagicSheet = {
  casts: CastRecord[];
  reactions?: SpellReaction[];
  additionalSpells?: {spell: EntryRef; releaseId: string; name: string; level: number; sourceName?: string}[];
};

export type CastOperation =
  | {kind: 'prepare'; selection: CastSelection; expectedTurn: Turn | null; expectedConcentrationId: string | null}
  | {kind: 'confirm' | 'announce'; intentId: string; intentRevision: number; replaceConcentration: boolean}
  | {kind: 'cancel'; intentId: string; intentRevision: number}
  | {kind: 'report'; intentId: string; intentRevision: number; total: number; targetIndex?: number; resultKind?: CastResultKind; finalResult?: boolean};

export type CastReceipt = {
  commandId: string; intentId: string; intentRevision: number; status: CastRecord['status']; revision: number; result?: CastResult;
};

function magicPath(campaign: string, character: string) {
  return `${campaignPath(campaign)}/characters/${encodeURIComponent(character)}/magic`;
}

export function readMagicSheet(campaign: string, character: string, signal?: AbortSignal) {
  return api<MagicSheet>(magicPath(campaign, character), {signal});
}

export function readDungeonMasterCasts(campaign: string, signal?: AbortSignal) {
  return api<{casts: CastRecord[]}>(`${campaignPath(campaign)}/magic`, {signal});
}

export function spellReference({packId, packVersion, entryId, revision}: EntryRef): EntryRef {
  return {packId, packVersion, entryId, revision};
}

export function readCastOptions(campaign: string, character: string, spell: EntryRef, signal?: AbortSignal) {
  return api<CastOptions>(`${magicPath(campaign, character)}/options`, {method: 'POST', body: {spell: spellReference(spell)}, signal});
}

export function previewCast(campaign: string, character: string, selection: CastSelection, signal?: AbortSignal) {
  return api<CastPreview>(`${magicPath(campaign, character)}/preview`, {method: 'POST', body: {selection}, signal});
}

export function castCommand(campaign: string, character: string, context: HitPointContext, operation: CastOperation, commandId: string) {
  return api<CastReceipt>(`${magicPath(campaign, character)}/commands`, {method: 'POST', body: {
    protocolVersion: 1, commandId, expectedRevision: context.revision, expectedSessionId: context.sessionId,
    expectedMembershipEpoch: context.membershipEpoch, operation,
  }});
}

export type SpellReactionTrigger = 'hit' | 'magicMissile' | 'observedCast';
export type SpellReaction = {
  id: string;
  revision: number;
  trigger: SpellReactionTrigger;
  status: 'pending' | 'accepted';
  spells: {spell: EntryRef; name: string}[];
  resolution?: {dc?: number; roll?: 'targetConstitutionSave' | 'casterAbilityCheck'} | null;
};

type OpenReaction = {kind: 'open'; trigger: SpellReactionTrigger; spell: EntryRef; originalLevel?: number; originCastId?: string};
type AnswerReaction = {kind: 'decline' | 'withdraw'; revision: number} | {kind: 'resolve'; revision: number; total: number};

export function spellReactionCommand(campaign: string, character: string, context: HitPointContext,
    operation: OpenReaction | AnswerReaction, commandId: string, id?: string) {
  const path = `${magicPath(campaign, character)}/reactions${id ? '/' + encodeURIComponent(id) : ''}`;
  return api<{id: string; revision: number; status: string}>(path, {method: 'POST', body: {
    protocolVersion: 1, commandId, expectedRevision: context.revision, expectedSessionId: context.sessionId,
    expectedMembershipEpoch: context.membershipEpoch, operation,
  }});
}
