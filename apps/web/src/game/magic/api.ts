import type { EntryRef } from '../../builder/api';
import { campaignPath } from '../../campaigns/api';
import { postCombat } from '../../combat/api';
import { api } from '../../ui/api';
import { applyHitPoints } from '../hp-api';
import type { CastResultLink, DamageType, HitPointContext, HitPointOperation, PreparedOperation, SpellSaveOutcome } from '../hp-model';

export type CastMode = 'cantrip' | 'ritual' | 'slot' | 'pact' | 'resource' | 'item' | 'dmException';
export type CastTarget =
  | {kind: 'self'}
  | {kind: 'person' | 'creature' | 'object'; id: string}
  | {kind: 'description' | 'area'; text: string};

export type VisibleTarget = {kind: 'person' | 'creature' | 'object'; id: string; name: string; tracked?: boolean; encounterName?: string; creatureType?: string};
type ResultTarget = {kind: CastTarget['kind']; id?: string; name: string};
type Turn = {encounterId: string; participantId: string; actionRevision: number};
export type MaterialTiming = 'effectEnd' | 'laterUse' | 'sequenceCompletion';
export type CastMaterial = {id: string; name: string; quantity: number; meetsValue?: boolean | null};
export type MaterialPart = {
  description: string; cost?: {amount: number; currency: string}; item?: {target: string}; quantity?: number; consumed?: boolean;
};
export type MaterialPartSelection = {index: number; itemId?: string; attested?: boolean};
export type MaterialBreakdown = {
  index: number; description: string; quantity: number; recipients: number; fromInventory: boolean; consumed: boolean;
};
type Component = {
  description?: string;
  cost?: {amount: number; currency: string};
  quantity?: number;
  consumed?: boolean;
  optionalConsumption?: boolean;
  consumptionTiming?: MaterialTiming;
  parts?: MaterialPart[];
  perRecipientIncludingCaster?: boolean;
};

export type SpellComponents = {verbal?: boolean; somatic?: boolean; material?: Component | null};
export type MagicRoll = {kind: 'damage' | 'healing'; count: number; sides: number; bonus: number};
export type DamageRoll = Omit<MagicRoll, 'kind'> & {types: Exclude<DamageType, 'generic'>[]};
export type CastDamageComponent = {type: Exclude<DamageType, 'generic'>; total: number; dice?: PhysicalDie[]};
export type MagicTime = {amount?: number; unit?: string; kind?: string; trigger?: string};
export type SavingThrow = {
  ability: 'str' | 'dex' | 'con' | 'int' | 'wis' | 'cha'; success: 'negates' | 'half' | 'unchanged' | 'custom';
};
export type SaveDamage = Omit<SavingThrow, 'success'> & {
  success: Exclude<SavingThrow['success'], 'custom'>; edition: '2014' | '2024'; type: Exclude<DamageType, 'generic'>;
  failed: number; succeeded: number;
};

export type CastOption = {
  spell: EntryRef; spellName: string; source: EntryRef; sourceName: string; mode: CastMode; level: number;
  edition: '2014' | '2024'; resourceId: string | null; itemId: string | null;
  grantChoiceId?: string;
  castingTimeVariant?: number;
  requiresNoCastingAbilityAttestation?: boolean;
  cost: number; consumeItem: boolean; remaining: number | null; available: boolean;
  additionalCosts?: {resourceId: string; name: string; cost: number; remaining: number}[];
  targetUsage?: {creatureTypes: string[]};
  ability: string | null; saveDc: number | null; attackBonus: number | null; formula: MagicRoll | null;
  damageProfile?: DamageRoll[];
  savingThrow?: SavingThrow;
  damageUpcast?: {components: number[]; additionalDice: number};
  attackBonusDice?: {count: number; sides: number; sign: 'add' | 'subtract'}[];
  attackMode?: 'normal' | 'advantage' | 'disadvantage';
  metaProfile?: {requiresSave: boolean; damageDice: boolean; attackRoll: boolean; singleCreature: boolean;
    damageTypes: string[]; charismaLimit: number; upcastTarget: boolean; automaticProjectiles?: boolean};
  castingTime: MagicTime; duration: MagicTime; range: {kind?: string; feet?: number};
  additionalCastingMinutes?: number; requiresCastingTimeAttestation?: boolean;
  compatibleMetamagic?: EntryRef[];
  targetLimit?: {kind: 'recipients' | 'projectiles'; maximum: number};
  targetScope?: 'self' | null;
  appliesEffect?: boolean;
  concentration: boolean; components: SpellComponents;
  focuses: {id: string; name: string; proof?: 'trained' | 'toolProficiency' | 'ownFocusWork'}[];
  componentExceptions?: string[];
  armorTraining?: boolean | null;
  requiredFocus?: {proficientTool: true; alternative?: 'infusedItem' | 'replicatedWandOrWeapon'} | null;
};

export type Metamagic = {
  reference: EntryRef; name: string; kind: 'distant' | 'extended' | 'quickened' | 'subtle' | 'careful' | 'heightened' | 'transmuted' | 'twinned'
    | 'empowered' | 'seeking';
  edition: '2014' | '2024'; resourceId: string; points: number; current: number;
};

export type Attestations = {
  voice: boolean; hands: boolean; material: boolean; ritualTime: boolean; tableTurn: boolean;
  wildShape?: boolean; occupiedByWeaponOrShield?: boolean; toolProficiency?: boolean; ownFocusWork?: boolean;
  castingTime?: boolean; armorTraining?: boolean; sequenceComplete?: boolean;
  noCastingAbility?: boolean; trackedCreaturePresent?: boolean;
};
export type CreatedMaterialSelection = {
  objectId: string; objectRevision: number; partIndex?: number; attested: boolean;
};

export type CastSelection = {
  spell: EntryRef; source: EntryRef; mode: CastMode; level: number;
  resourceId: string | null; itemId: string | null;
  grantChoiceId?: string;
  castingTimeVariant?: number;
  damageScalingComponent?: number;
  summonVariant?: string;
  metaChoices?: {targetIndices?: number[]; fromDamage?: string; toDamage?: string};
  targets: CastTarget[]; allocations?: number[]; focusId?: string; materialId?: string; consumeOptionalMaterial?: boolean;
  materialParts?: MaterialPartSelection[];
  createdMaterial?: CreatedMaterialSelection;
  attestations: Attestations; metamagic: EntryRef[]; turnPool?: string; recordedAction?: string; reactionId?: string; exceptionReason?: string;
};

export type CastContext = HitPointContext & {
  expectedTurn: Turn | null;
  concentrationId: string | null;
};

type SummonVariant = {id: string; name: string};

export type CastOptions = CastContext & {
  canCast: boolean; options: CastOption[]; targets: VisibleTarget[];
  inBeastForm?: boolean;
  spellIdentification?: boolean;
  materials: CastMaterial[]; metamagic: Metamagic[];
  materialPartItems?: CastMaterial[][];
  summonVariants?: SummonVariant[];
  requiresInventoryMaterial?: boolean;
};

export type CastPreview = {
  option: CastOption;
  spellIdentification?: boolean;
  identifiedItem?: {status: 'itemFacts'; requiresAttunement: boolean; charges: number | null}
    | {status: 'tableAdjudication'};
  summonVariant?: SummonVariant;
  targets: ResultTarget[];
  allocations?: number[];
  metamagic: Metamagic | null;
  metamagicEffect?: {kind: string; targets?: number[]; save?: string; zeroOnSuccess?: boolean;
    fromDamage?: string; toDamage?: string; effectiveLevel?: number} | null;
  postRollOptions?: PostRollOption[];
  castingCheck?: {sides:20|4; outcome:'delay'|'failure'; mayReplaceConcentration:boolean} | null;
  longCasting?: {canBegin: boolean; replacesConcentration: boolean} | null;
  missing: string[];
  ready: boolean;
  payment: {pool?: string; available?: boolean; recorded?: string | null; recordedOptions?: {id: string; name?: string}[]} | null;
  materialCost: {id: string; quantity: number} | null;
  materialBreakdown?: MaterialBreakdown[];
  createdMaterial?: CreatedMaterialSelection;
  interruptionReason?: string;
  deferredMaterial?: {status:'pending'|'settled'; timing: 'effectEnd' | 'laterUse'; quantity:number; fromInventory:boolean} | null;
  expectedTurn: Turn | null;
  concentrationId: string | null;
  replacesConcentration: boolean;
  revision: number;
};

export type CastResultKind = 'damage' | 'healing' | 'attackTotal' | 'saveTotal' | 'quantity';
export type PhysicalDie = {sides: number; value: number};
export type PostRollOption = {reference: EntryRef; name: string; kind: 'empowered' | 'seeking'; points: number; charismaLimit: number};
export type CastResultEntry = {
  total: number; kind?: CastResultKind | null; targetIndex?: number | null; dice?: PhysicalDie[]; missed?: boolean;
  reroll?: {kind: PostRollOption['kind']; originalTotal: number; originalDice: PhysicalDie[]} | null;
  success?: boolean;
  noSaveDamage?: boolean;
  linkedPhysicalSave?: boolean;
  rollMode?: 'normal' | 'advantage' | 'disadvantage';
  damageSubstitution?: {from: string; to: string};
  damageComponents?: CastDamageComponent[];

};
export type SavingThrowReceipt = {rollId: string; revision: number; label: string; total: number};

export function readSavingThrowReceipts(campaign: string, cast: string, targetIndex: number, signal: AbortSignal) {
  return api<{choices: SavingThrowReceipt[]; canRequest: boolean; pending: boolean}>(campaignPath(campaign) +
    '/magic/' + cast + '/saving-throw-receipts?targetIndex=' + targetIndex, {signal});
}

export function requestCastSavingThrow(campaign: string, cast: CastRecord,
    context: HitPointContext, targetIndex: number, commandId: string) {
  return api<{rollId: string}>(campaignPath(campaign) + '/magic/' + cast.id + '/saving-throw-receipts', {
    method: 'POST',
    body: {protocolVersion: 1, commandId, expectedSessionId: context.sessionId,
      expectedMembershipEpoch: context.membershipEpoch, castRevision: cast.intentRevision, targetIndex},
  });
}

export type CastResult = CastResultEntry & {entries?: CastResultEntry[]};

export type CastRecord = {
  id: string;
  intentRevision: number;
  characterId: string;
  characterName: string;
  castAt?: string | null;
  targetDisposition?: 'eligible' | 'invalid' | 'spent';
  status: 'prepared' | 'casting' | 'delayed' | 'announced' | 'confirmed' | 'resolved' | 'cancelled' | 'interrupted';
  selection: CastSelection;
  preview: CastPreview;
  result: CastResult | null;
  reaction?: {id: string; trigger: SpellReactionTrigger; status: string;
    resolution?: {dc?: number; interrupted?: boolean; preventsMissiles?: boolean} | null} | null;
};

export type MagicSheet = {
  casts: CastRecord[];
  reactions?: SpellReaction[];
  additionalSpells?: {spell: EntryRef; releaseId: string; name: string; level: number; sourceName?: string}[];
};

export type CastOperation =
  | {kind: 'prepare'; selection: CastSelection; expectedTurn: Turn | null; expectedConcentrationId: string | null}
  | {kind: 'confirm' | 'announce'; intentId: string; intentRevision: number; replaceConcentration: boolean; castingDie?:number; contactThroughout?: boolean}
  | {kind: 'beginLongCast'; intentId: string; intentRevision: number; replaceConcentration: boolean}
  | {kind: 'finishLongCast'; intentId: string; intentRevision: number; elapsedAttested: boolean; abandon: boolean;
    recordedAction?: string; contactThroughout?: boolean; createdMaterial?: CreatedMaterialSelection}
  | {kind: 'settleMaterial'; intentId: string; intentRevision: number; eventAttested: true}
  | {kind: 'finishDelayed'; intentId: string; intentRevision: number; abandon: boolean;
    nextTurnAttested: boolean; recordedAction?: string; contactThroughout?: boolean}
  | {kind: 'cancel'; intentId: string; intentRevision: number}
  | {kind: 'report'; intentId: string; intentRevision: number; total: number; targetIndex?: number;
    resultKind?: CastResultKind; finalResult?: boolean; dice?: PhysicalDie[]; missed?: boolean; damageComponents?: CastDamageComponent[];
    saveReceipt?: Pick<SavingThrowReceipt, 'rollId' | 'revision'>}
  | {kind: 'reroll'; intentId: string; intentRevision: number; resultIndex: number; metamagic: EntryRef;
    replacements: {index: number; value: number}[]; finalResult?: boolean};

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

export type SpellReactionTrigger = 'incomingAttack' | 'magicMissile' | 'observedCast';
export type SpellReaction = {
  id: string;
  revision: number;
  trigger: SpellReactionTrigger;
  status: 'pending' | 'accepted';
  spells: {spell: EntryRef; name: string}[];
  resolution?: {dc?: number; roll?: 'targetConstitutionSave' | 'casterAbilityCheck'} | null;
};

export function readProjectileReactionOrigins(campaign: string, character: string, signal?: AbortSignal) {
  return api<{projectileOrigins?: string[]}>(`${magicPath(campaign, character)}/reactions`, {signal});
}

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

type ActiveCastForm = {effectId: string; form?: EntryRef; object?: CreatureObjectSelection["object"]};
export type CastEffectTarget = {characterId: string; name: string; revision: number; applied: boolean; antimagicProtected?: boolean; activeForm?: ActiveCastForm};
export type CastEffectCreature = {encounterId: string; participantId: string; name: string; expectedRevision: number; applied: boolean; antimagicProtected?: boolean; activeForm?: ActiveCastForm | null};
export type CastEffectRecipient = CastEffectTarget | CastEffectCreature;
export type CastForm = {name: string; challenge: number; form: EntryRef};
export type ObjectSize = 'tiny' | 'small' | 'medium' | 'large' | 'huge' | 'gargantuan';
type AvailableObjectForm = {objectId: string; objectRevision: number; name: string;
  encounterId: string; encounterRevision: number; available: true};
export type CastFormGear = {worn?: string[]; dropped?: {itemId: string; revision: number}[]};
export type CreatureObjectSelection = {
  object: {name: string; size: ObjectSize; armorClass: number; hitPoints: number};
  targetSize: ObjectSize; visibleTarget: boolean; nonmagicalWholeObject: boolean;
  targetIsShapechanger?: false; distanceFeet: number;
};
export type CastFormSelection = CastFormGear & {form: EntryRef; temporaryChoice?: 'keep' | 'replace'; targetIsShapechanger?: false; seen?: boolean};
export type CastReduction = {effectId: string; name: string; stat: 'hpMaximum' | 'str' | 'dex' | 'con' | 'int' | 'wis' | 'cha'; amount: number; attestEquivalent: boolean};
export type CastRestoration = {effectId: string; targetTouched: boolean; equivalenceNote?: string};
export type CastEffectOptions = Omit<HitPointContext, 'revision'> & {
  castRevision: number; available: boolean; targets: CastEffectTarget[]; creatures?: CastEffectCreature[];
  requiresWholeTargetInside?: boolean; requiredOutcome?: 'attackHit' | 'failedSave' | 'willing' | null;
  requiresForm?: boolean; permitsWilling?: boolean;
  requiresShapechangerAttestation?: boolean; offersTemporaryChoice?: boolean;
  requiresSeenForm?: boolean;
  objectForm?: AvailableObjectForm | {objectId: string; available: false; applied?: boolean};
  creatureToObject?: {excludesShapechangers: boolean; rangeFeet: number};
  gearChoices?: 'chosen' | 'adapted' | null;
  formReselection?: {casterId: string; expectedTurn: Turn | null; rule: {targets: 'caster' | 'affected'}} | null;
  requiresCurseTargetTouched?: boolean;
  restoresReduction?: boolean;
  restorableReductions?: Record<string, CastReduction[]>;
};

function castEffectsPath(campaign: string, cast: string) {
  return `${campaignPath(campaign)}/magic/${encodeURIComponent(cast)}/effects`;
}

export function readCastEffectOptions(campaign: string, cast: string, signal?: AbortSignal) {
  return api<CastEffectOptions>(castEffectsPath(campaign, cast), {signal});
}

export function readObjectCastForms(campaign: string, cast: string, size: ObjectSize, q: string, signal: AbortSignal) {
  const query = new URLSearchParams({size,q});
  return api<{forms: CastForm[]}>(`${castEffectsPath(campaign,cast)}/object-form?${query}`,{signal});
}

export function applyObjectCastForm(campaign: string, cast: string, options: CastEffectOptions,
    target: AvailableObjectForm, choice: {form: EntryRef; size: ObjectSize; distanceFeet: number}, commandId: string) {
  return api<{participantId: string}>(`${castEffectsPath(campaign,cast)}/object-form`,{method:'POST',body:{
    protocolVersion:1,commandId,expectedMembershipEpoch:options.membershipEpoch,expectedSessionId:options.sessionId,
    castRevision:options.castRevision,objectId:target.objectId,objectRevision:target.objectRevision,
    encounterId:target.encounterId,encounterRevision:target.encounterRevision,confirmedAtTable:true,...choice,
  }});
}

export function readCastForms(campaign: string, cast: string, target: CastEffectRecipient, q: string, signal: AbortSignal) {
  const query = new URLSearchParams({q});
  if ('characterId' in target) query.set('characterId', target.characterId);
  else {
    query.set('encounterId', target.encounterId);
    query.set('participantId', target.participantId);
  }
  return api<{forms: CastForm[]}>(`${castEffectsPath(campaign, cast)}/forms?${query}`, {signal});
}

export function reselectCastForms(campaign: string, cast: string, options: CastEffectOptions,
    commandId: string, confirmedAtTable: boolean, choices: {target: CastEffectRecipient; transformation: CastFormSelection}[]) {
  const forms = choices.map(({target, transformation}) => ({
    recipient: 'characterId' in target
      ? {kind: 'character', characterId: target.characterId, expectedRevision: target.revision}
      : {kind: 'creature', encounterId: target.encounterId, participantId: target.participantId, expectedRevision: target.expectedRevision},
    effectId: target.activeForm?.effectId,
    expectedForm: target.activeForm?.form,
    transformation,
  }));
  return api<{castRevision: number}>(`${castEffectsPath(campaign, cast)}/forms`, {method: 'POST', body: {
    protocolVersion: 1, commandId, expectedMembershipEpoch: options.membershipEpoch,
    expectedSessionId: options.sessionId, castRevision: options.castRevision,
    expectedTurn: options.formReselection?.expectedTurn ?? null, confirmedAtTable, forms,
  }});
}

export type CastAttackDefenseOptions = {
  sessionId: string; membershipEpoch: string; castRevision: number;
  targets: ({index: number; name: string; redirected: boolean} &
    ({kind: 'character'; characterId: string} | {kind: 'creature'; id: string} | {kind: 'description'}))[];
  candidates: {characterId: string; name: string}[];
  creatures: {id: string; name: string}[];
};
export type AttestedCastTarget = {kind: 'character' | 'creature'; id: string; withinRange: boolean};

function castAttackDefensePath(campaign: string, cast: string) {
  return `${campaignPath(campaign)}/magic/${encodeURIComponent(cast)}/attack-defense`;
}

export function readCastAttackDefense(campaign: string, cast: string, signal: AbortSignal) {
  return api<CastAttackDefenseOptions>(castAttackDefensePath(campaign, cast), {signal});
}

export function applyCastAttackDefense(campaign: string, cast: string, options: CastAttackDefenseOptions,
    targetIndex: number, attackMode: 'melee' | 'ranged', targetShieldHeld?: boolean,
    redirect?: import('../../narrative/rolls').AttackRedirect, attestedTarget?: AttestedCastTarget) {
  return api<{castRevision: number; target: {name: string} &
    ({kind: 'character'; characterId: string} | {kind: 'creature'; id: string});
    contextualArmorClass?: {value: number; bonus: number}}>(
    castAttackDefensePath(campaign, cast), {method:'POST', body:{
      protocolVersion:1, commandId:crypto.randomUUID(), expectedMembershipEpoch:options.membershipEpoch,
      expectedSessionId:options.sessionId, castRevision:options.castRevision,
      targetIndex, attackMode, targetShieldHeld, redirect, attestedTarget,
    }});
}

export function applyCastEffect(campaign: string, cast: string, options: CastEffectOptions,
    target: CastEffectRecipient, commandId: string, wholeTargetInside?: boolean,
    attestedOutcome?: CastEffectOptions['requiredOutcome'] | 'willing', transformation?: CastFormSelection, curseTargetTouched?: boolean,
    restoration?: CastRestoration, creatureToObject?: CreatureObjectSelection) {
  const scope = 'characterId' in target ? {characterId: target.characterId, expectedRevision: target.revision} :
    {encounterId: target.encounterId, participantId: target.participantId, expectedRevision: target.expectedRevision};
  return api<{effectId: string; revision: number}>(castEffectsPath(campaign, cast), {
    method: 'POST', body: {
      protocolVersion: 1, commandId, expectedMembershipEpoch: options.membershipEpoch,
      expectedSessionId: options.sessionId, castRevision: options.castRevision, wholeTargetInside, attestedOutcome,
      transformation, creatureToObject, curseTargetTouched, restoration, ...scope,
    },
  });
}

export type CastHealthTarget = {
  id: string; name: string; revision: number;
  manualDamage?: boolean;
  settled?: {amount: number; commandId: string; effectiveAmount?: number; saveOutcome?: SpellSaveOutcome} | null;
  damageProtection?: 'pending' | 'prevented' | null;
  antimagicProtected?: boolean;
} & ({kind: 'character'} | {kind: 'creature'; encounterId: string});
export type CastHealthResult = {
  resultIndex: number; kind: 'damage' | 'healing'; reportedTotal: number; targets: CastHealthTarget[];
  damageComponents?: CastDamageComponent[];
  saveDamage?: SaveDamage;
};
export type CastHealthOptions = Omit<HitPointContext, 'revision'> & {castRevision: number; results: CastHealthResult[]};

export function readCastHealthOptions(campaign: string, cast: string, signal?: AbortSignal) {
  return api<CastHealthOptions>(`${campaignPath(campaign)}/magic/${encodeURIComponent(cast)}/health`, {signal});
}

export function applyCastHealth(campaign: string, context: PreparedOperation, target: CastHealthTarget,
    castResult: CastResultLink, commandId: string) {
  if (target.kind === 'character') return applyHitPoints(campaign, target.id, context, undefined, commandId, castResult);
  return postCombat(campaign, {
    protocolVersion: 1, commandId, encounterId: target.encounterId, kind: 'creatureHp',
    expectedMembershipEpoch: context.membershipEpoch, expectedSessionId: context.sessionId, expectedRevision: context.revision,
    payload: {participantId: target.id, operation: context.operation, castResult},
  });
}

export function castHealthOperation(kind: CastHealthResult['kind'], amount: number): HitPointOperation {
  return kind === 'healing' ? {kind: 'heal', amount} : {kind: 'damage', basis: 'final', parts: [{type: 'generic', amount}]};
}

export type RecognitionPhase = 'duringCasting' | 'afterEffect';
export type RecognitionOrigin =
  | {kind: 'tracked'; castId: string; revision: number}
  | {kind: 'table'; spell: EntryRef; level: number; castingClass: EntryRef | null;
      otherCaster: boolean; perceivedComponent: 'verbal' | 'somatic' | 'material' | null};
export type RecognitionContext = {
  sources: {name: string; reference: EntryRef}[];
  sessionId: string | null;
  membershipEpoch: string;
  sheetRevision: number;
  recordedCombat: boolean;
  encounter: [string, number] | null;
};

export function readSpellRecognition(campaign: string, character: string, signal: AbortSignal) {
  return api<RecognitionContext>(magicPath(campaign, character) + '/spell-recognition', {signal});
}

export function openSpellRecognition(campaign: string, character: string, context: RecognitionContext,
    action: EntryRef, phase: RecognitionPhase, origin: RecognitionOrigin, tableCostAvailable: boolean,
    commandId: string) {
  return api<{rollId: string}>(magicPath(campaign, character) + '/spell-recognition', {
    method: 'POST',
    body: {protocolVersion: 1, commandId, expectedSessionId: context.sessionId,
      expectedMembershipEpoch: context.membershipEpoch, expectedSheetRevision: context.sheetRevision,
      expectedEncounter: context.encounter, action, phase, origin, observedCasting: phase === 'duringCasting',
      observedEffect: phase === 'afterEffect', tableCostAvailable},
  });
}

export function resolveSpellRecognition(campaign: string, character: string, roll: string,
    epoch: string, session: string, revision: number, commandId: string) {
  return api<{success: boolean}>(magicPath(campaign, character) + '/spell-recognition/' + encodeURIComponent(roll), {
    method: 'POST',
    body: {protocolVersion: 1, commandId, expectedSessionId: session,
      expectedMembershipEpoch: epoch, expectedRevision: revision},
  });
}
