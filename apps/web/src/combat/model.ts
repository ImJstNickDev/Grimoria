import type { SuppressionSource } from '../game/effects-api';
import type { DeclaredEffectModifier, EffectModifier } from '../game/effects-api';
import type { DamageType, Defense, RuleMode } from '../game/hp-model';
import type { EntryRef } from '../builder/api';
import type { EntryTarget } from '../catalog/api';

export const combatModes = { public: 'Public', discover: 'Discover', hidden: 'Hidden' } as const;
export type CombatMode = keyof typeof combatModes;
export const combatPhases = {
  preparation: 'Preparazione', initiative: 'Raccolta dell’iniziativa',
  running: 'Combattimento in corso', concluded: 'Incontro concluso',
} as const;
export const creatureKinds = {
  enemy: 'Nemico', ally: 'Alleato', neutral: 'Neutrale', familiar: 'Famiglio', summon: 'Creatura evocata',
} as const;
type CreatureKind = keyof typeof creatureKinds;
export const visibilityLabels = {
  identity: 'Identità', creatureType: 'Tipo di creatura', initiative: 'Iniziativa', health: 'Salute qualitativa',
  conditions: 'Condizioni divulgabili', death: 'Stato di morte',
} as const;
export type Visibility = Record<Exclude<keyof typeof visibilityLabels, 'creatureType'>, boolean> & {creatureType?: boolean};
export const defaultVisibility: Visibility = { identity: false, creatureType: false, initiative: true, health: false, conditions: false, death: false };
export type CreatureSeed = {
  name: string;
  kind: CreatureKind;
  quantity: number;
  maxHp?: number;
  armorClass?: number;
  speedFeet?: number;
  group?: string;
  controller?: string;
  creatorBinding?: boolean;
  sharedTurn?: boolean;
  reference?: Required<Pick<EntryTarget, 'entryId' | 'releaseId' | 'revision'>>;
  visibility?: Visibility;
  notes?: string;
};

export type DefinitionDraft = {
  id?: string;
  title: string;
  notes: string;
  mode: CombatMode;
  creatures: CreatureSeed[];
};
export type Definition = DefinitionDraft & { id: string; revision: number };
export type InitiativeRow = { id: string; name: string; total?: number | null; members: string[] };
export type EffectDuration = {
  status: 'counting' | 'suspended';
  anchor: 'activatorReturn' | 'turnStart' | 'turnEnd';
  roundsRemaining: number;
  anchorParticipantId?: string;
};
export type CleansableCondition = 'blinded' | 'charmed' | 'deafened' | 'poisoned';
export type CombatEffect = {
  cleansableCondition?: CleansableCondition | null;
  id: string;
  name: string;
  description: string;
  source?: string;
  reference?: EntryRef;
  concentration: boolean;
  modifiers: EffectModifier[];
  declaredModifiers?: DeclaredEffectModifier[];
  condition?: string;
  duration?: EffectDuration;
  magicallySuppressed?: boolean;
  suppressible?: boolean;
  summonResistance?: boolean;
  antimagicAreaImmune?: boolean;
  suppressingSources?: string[];
};
export type MovementMode = 'walk' | 'fly' | 'climb' | 'swim' | 'burrow';
export type MovementBudget = { mode: MovementMode; maximum: number; remaining: number; available: boolean; dashBonusAtTable: boolean; restriction?: string | null };
export type CreatureMovement = {
  speeds: { mode: MovementMode; baseFeet: number; feet: number }[];
  hover: boolean;
  notes: string[];
  unresolvedModes: MovementMode[];
};
export type AdditionalActionChoice = 'attackOnce' | 'dash' | 'disengage' | 'dodge' | 'hide' | 'utilize' | 'weaponAttackOnce' | 'useObject';
export type EconomyPool = {
  id: string;
  kind: 'action' | 'bonusAction' | 'reaction' | 'movement' | 'capacity';
  label: string;
  maximum: number;
  used: number;
  remaining: number;
  source?: string;
  restrictions?: string[];
  options?: string[];
  actionChoices?: AdditionalActionChoice[];
  canDash?: boolean;
  canHelp?: boolean;
  movementModes?: MovementBudget[];
  available: boolean;
  reset?: 'startTurn' | 'encounter' | 'manual';
};
export type Economy = {
  revision: number;
  canTrack: boolean;
  mode: RuleMode;
  pools: EconomyPool[];
  restrictions?: string[];
  helpSkills?: string[];
  dashModes?: { mode: MovementMode; feet: number; restriction?: string | null }[];
  dashRestrictions?: string[];
};
export type CreatureRecovery = 'shortRest' | 'longRest' | 'shortOrLongRest';
export type CreatureDamageType = Exclude<import('../game/hp-model').DamageType, 'generic'>;
export type CreatureDamageDice = {type: CreatureDamageType; dice: {count: number; sides: number; bonus: number}};
export type CreatureAttackSource = 'rangedWeapon' | 'meleeWeapon' | 'spellAttack' | 'otherAttack';
export type CreaturePhysicalAttack = {name: string; modifier: number; mode: 'melee' | 'ranged'; source: CreatureAttackSource;
  damage: CreatureDamageDice[]};
export type CreatureSize = 'tiny' | 'small' | 'medium' | 'large' | 'huge' | 'gargantuan';
export type CreatureGrappleAttack = {rule: CreaturePhysicalAttack; rangeFeet: number; maximumSize: CreatureSize};
type GrappleLink = {id: string; holderId: string; holderName: string; canEscape: boolean};
export type CreatureGrapple = GrappleLink & {escapeDc: number; contest?: never};
export type ClassicGrappleLink = GrappleLink & {contest: true; escapeSource: ClassicGrappleSource};
export type ClassicGrappleSource = {releaseId: string; revision: number; entryId: string};
export type ClassicGrappleProfile = {grapple: ClassicGrappleSource; escape: ClassicGrappleSource; name: string};
type ClassicCheck = {kind: 'physicalTotal'} |
  {kind: 'requestedRoll'; status: string; revision?: number};
export type ClassicGrapple = {eligible: {effectId: string; escape: ClassicGrappleSource}[]; attempt: {
  id: string; effectId: string; check: 'athletics' | 'acrobatics'; target: ClassicCheck; holder: ClassicCheck;
} | null};
export type PhysicalSaveMode = 'normal' | 'advantage' | 'disadvantage';
export type PhysicalSaveOffer = {
  mode: PhysicalSaveMode;
  automaticFailure: boolean;
  bonusDice?: import('../narrative/rolls').PhysicalDie[];
  physicalDice?: { token: string; dice: import('../narrative/rolls').PhysicalDie[] };
};
export type CreaturePhysicalSave = {ability: 'str' | 'dex' | 'con' | 'int' | 'wis' | 'cha'; dc: number;
  success: 'half' | 'none'; canTargetSource: boolean; damage: CreatureDamageDice[]};
export type CreaturePhysicalWeb = {modifier: number; armorClass: number; hitPoints: number; escapeDc: number;
  immunities: CreatureDamageType[]; vulnerabilities: CreatureDamageType[]};
export type CreatureWeb = {id: string; escapeDc: number; armorClass?: number; hitPoints?: number; maximum?: number;
  immunities?: CreatureDamageType[]; vulnerabilities?: CreatureDamageType[]};
export type CreatureActionDamage = {id: string; actionId: string; targetId: string; sourceId: string; critical: boolean;
  attackMode: 'melee' | 'ranged' | null;
  withinFiveFeet?: boolean | null;
  title?: string | null;
  attackSource: CreatureAttackSource | 'notAttack';
  damage: {type: CreatureDamageType; amount: number}[]};
export type CreatureHitReaction = {
  id: string;
  sourceId: string;
  targetId: string;
  name: string;
  canUse: boolean;
  triggerReachFeet: number | null;
  attacks: (CreaturePhysicalAttack & {
    index: number;
    reachFeet: number;
    requiresReachConfirmation: boolean;
    withinReach: boolean;
    criticalOnHit: boolean;
    rollMode: 'normal' | 'advantage' | 'disadvantage';
  })[];
};
export type CreatureRetaliation = {id: string; sourceId: string; targetId: string; title: string; damage: CreatureDamageDice};
export type RetaliationAttackRoll = {rollId: string; revision: number; attackerId: string; targetId: string; label: string;
  critical: boolean; attackSource: CreatureAttackSource | null; withinFiveFeet: boolean | null;
  retaliationEligible?: boolean; typedHitFeats?: TypedHitFeat[]};
export type HitFeatSize = 'tiny' | 'small' | 'medium' | 'large' | 'huge' | 'gargantuan';
export type TypedHitFeat = {source: EntryRef; name: string; hitAvailable: boolean; criticalAvailable: boolean; profile: {
  version: 1; damageType: DamageType;
  exclusiveGroup?: string;
  onHit?: 'moveFiveFeet' | 'rerollDamageDie' | 'reduceSpeedTenFeet';
  onCritical?: 'attacksAgainstAdvantage' | 'extraTypedDamageDie' | 'targetAttackDisadvantage';
}};
export type TypedHitChoice = {source: EntryRef; hit?:
  {kind: 'moveFiveFeet'; attackerSize: HitFeatSize; targetSize: HitFeatSize; distanceFeet: 5; destinationUnoccupied: true}
  | {kind: 'rerollDamageDie'; part: number; sides: number; originalFace: number; newFace: number; subtotalWithoutDie?: number}
  | {kind: 'reduceSpeedTenFeet'};
  extraCriticalDie?: {part: number; sides: number; face: number; subtotalBeforeFloor?: number};
};
export type CreatureAttackCircumstances = {withinFiveFeet?: boolean; advantage: boolean; disadvantage: boolean};
export type CreatureAttackMode = {mode: 'normal' | 'advantage' | 'disadvantage'; dice: 1 | 2; revision: number; helpId?: string | null};
export type CreatureActionView = {
  damageReaction?: { id: string; name: string; opportunity?: { id: string; canUse: boolean;
    radiusFeet: number; eligibleTargets: string[]; physicalSave: CreaturePhysicalSave;
    conditionOnFailure?: {name: string; rounds: number} | null } } | null;
  canAttestContact?: boolean;
  contactNeedsDistance?: boolean;
  retaliationNeedsDistance?: boolean;
  retaliationCanUseMeleeHit?: boolean;
  visit: number | null;
  physicalAttacks?: {id: string; rangeFeet: number; rule: CreaturePhysicalAttack; canUse: boolean}[];
  recharge: { id: string; name: string; minimum: number | null; maximum: number; remaining: number;
    recovery: CreatureRecovery | null; attestation: 'cast' | 'failedSave' | null; ready: boolean; lastRoll: number | null;
    canRoll: boolean; canUse: boolean; physicalSave?: CreaturePhysicalSave | null; physicalWeb?: CreaturePhysicalWeb | null;
    spherePlacementRangeFeet?: number | null }[];
  legendary: {
    maximum: number; remaining: number; hasLair: boolean; inLair: boolean; windowId: string | null; spentWindowId: string | null;
    actions: { id: string; name: string; cost: number; canUse: boolean; usedThisCycle: boolean; mythic: boolean;
      healingRoll: {count: number; sides: number} | null; temporaryHitPoints?: number | null;
      requiresRayTarget?: boolean;
      physicalAttack?: CreaturePhysicalAttack | null; grapple?: CreatureGrappleAttack | null;
      disruptGrappledConcentration?: CreatureDamageDice[] | null }[];
  } | null;
  grapple?: (CreatureGrappleAttack & {canUse: boolean}) | null;
  lairClairvoyance?: boolean;
  states: { id: string; label: string; active: boolean }[];
  phase: { name: string; active: boolean; used: boolean; elapsedMinutes: number; maximumMinutes: number | null;
    recovery: CreatureRecovery; summon?: { rangeFeet: number; names: string[] } | null } | null;
};
export type HelpScope = { kind: 'task'; task: string } | { kind: 'skill'; stat: string }
  | { kind: 'tool'; tool: string; toolReference?: EntryRef } | { kind: 'attack'; target: string };
export type HelpSource = { entryId: string; releaseId: string; revision: number; name: string; edition: string;
  rule: { check: 'task' | 'proficientSkillOrTool'; attack: 'selectedAlly' | 'firstAlly' } };
export type CreatureSphereView = { concentrationId: string; position: string; movementFeet: number;
  canMove: boolean; visit: number; save: CreaturePhysicalSave };
export type CreatureSphereEnd = { id: string; visit: number; source: string; targetId: string; target: string;
  position: string; radiusFeet: number; save: CreaturePhysicalSave };
export type CombatParticipant = {
  id: string;
  name: string;
  kind: CreatureKind | 'character';
  characterId?: string;
  sheetRevision?: number;
  controller?: string;
  own?: boolean;
  actionRevision?: number;
  formExit?: {effectId: string; available: boolean};
  transformation?: {form?: EntryRef; suppressed?: boolean; retained?: string[]; blocksSpeech: boolean};
  summonId?: string;
  transformedObject?: string;
  summoner?: string;
  summonCanDismiss?: boolean;
  summonControlLost?: boolean;
  summonPlacement?: string;
  sharesControllerLanguages?: boolean;
  summonDurationMinutes?: number;
  turnActive?: boolean;
  rowId: string | null;
  visibility?: Visibility;
  hp?: number;
  maxHp?: number;
  temporaryHp?: number;
  armorClass?: number;
  speedFeet?: number;
  health?: string;
  dead?: boolean;
  conditions?: string[];
  typedHitAttacksAgainstAdvantage?: boolean;
  typedHitAttackDisadvantage?: boolean;
  webs?: CreatureWeb[];
  grapples?: (CreatureGrapple | ClassicGrappleLink)[];
  classicGrapple?: ClassicGrapple;
  statBlock?: Record<string, unknown>;
  creatureMovement?: CreatureMovement;
  reference?: CreatureSeed['reference'];
  notes?: string;
  effects?: CombatEffect[];
  effectSaves?: CreatureEffectSave[];
  creatureActions?: CreatureActionView;
  creatureSphere?: CreatureSphereView;
  creatureType?: string;
  magicSuppressedSummon?: string[];
  antimagicCone?: { name: string; distanceFeet: number; sighted: boolean; canOrient: boolean; visit: number;
    rays: number | null; current: {id: string; direction: string; eyeOpen: boolean; blinded: boolean} | null };
  antimagicZones?: string[];
  help?: { id: string; role: 'helper' | 'beneficiary'; helperName?: string }[];
  economy?: Economy;
  hpRules?: { mode: RuleMode; defenses: Defense[] };
  concentration?: { id: string; name: string; roundsRemaining: number | null;
    durationStatus: 'suspended' | 'counting' | null; canApplyEffects?: boolean;
    lair?: { ability: 'int'; sensor: {location: string; distanceFeet: number; familiarity: 'familiar' | 'obvious'; sense: 'seeing' | 'hearing'} };
  };
  creatureProgression?: { source: NonNullable<CreatureSeed['reference']>; level: number } | null;
  sidekick?: { classSource: NonNullable<CreatureSeed['reference']>; level: 1 | 2; hitDice: { count: number; sides: number } };
  survivorAdvancement?: { level: 1 | 2 | 3; hitDice: { count: number; sides: number } };
  survivorTalents?: {
    openLevels: (2 | 3)[];
    options: { id: string; label: string; kind: SurvivorProficiencyKind; count: number }[];
    choices: { level: 2 | 3; choiceId: string; label: string; kind: SurvivorProficiencyKind; proficiencies: string[] }[];
  };
};
export type SurvivorProficiencyKind = 'savingThrow' | 'skill';
export type CreatureEffectSave = {
  id: string;
  effectId: string;
  ability: 'str' | 'dex' | 'con' | 'int' | 'wis' | 'cha';
  visit: number;
  physicalSaveOffer?: PhysicalSaveOffer;
};
export type LogEvent = { id?: string; kind: string; at: string; detail: unknown };
export type ReplacementPayment = { pool: 'action' | 'actionSurge'; available: boolean; recordedActionId: string | null };
export type ReplacementSaveAbility = 'str' | 'dex' | 'con' | 'int' | 'wis' | 'cha';
export type ItemReplacementSource = {
  participantId: string; itemId: string; itemRevision: number; name: string; presence: 'held' | 'worn'; rangeFeet: number;
  dc: number; saveAbility: ReplacementSaveAbility; payments: ReplacementPayment[];
};
export type ItemReplacementPending = {
  id: string; participantId: string; targetId: string; attackNumber: number; attestedAttackCount: number; dc: number;
  saveAbility: ReplacementSaveAbility; successDamage: 'half' | 'none'; damage: CreaturePhysicalSave['damage'];
  rollId: string | null; recordPhysicalSave: boolean; recordedSaveSucceeded: boolean | null; recordedAutomaticFailure?: boolean;
  physicalSaveOffer?: PhysicalSaveOffer;
};
export type ItemConditionCleansing = {
  participantId: string; itemId: string; itemRevision: number; name: string; presence: 'held' | 'worn';
  profile: { timing: 'action' | 'bonusAction'; rangeFeet: number; allowSelf: boolean; conditions: CleansableCondition[]; diseaseAtTable: boolean };
};
export type BoundCallState = 'bound' | 'absent' | 'ready' | 'scheduled' | 'awaitingPlacement' | 'arrived' | 'unavailable'
  | 'detached' | 'dismissed' | 'expired' | 'bearerDead' | 'creatureDead';
export type BoundCreatureCall = {
  itemId: string; itemRevision: number | null; itemName: string; participantId: string;
  state: BoundCallState; callId?: string | null; arrivalVisit?: number | null; canSchedule?: boolean; canReattest?: boolean;
  canDismiss?: boolean; requiresControlConfirmation?: boolean;
  creatureId?: string; creatureName?: string; rangeFeet?: number;
  placement?: { position: string; distanceFeet: number; unoccupied: boolean } | null;
  presence?: { id: string; state: BoundCallState; elapsedMinutes: number; durationMinutes: number };
  reformation?: {
    episodeId: string; pending: boolean; canAttest: boolean; destinationLabel: string; withinMinutes: number;
    maximumHitPoints: number | null;
  };
};
export type BoundCallCandidate = {
  itemId: string; itemRevision: number; itemName: string; participantId: string;
  bearerName: string; creatures: { id: string; name: string }[]; requiresControlConfirmation?: boolean;
};
export type BoundCallTransfer = {
  sourceEncounterId: string; sourceTitle: string; creatureName: string;
  itemId: string; itemName: string; itemRevision: number; participantId: string;
  state: 'absent' | 'scheduled' | 'awaitingPlacement' | 'arrived'; rangeFeet: number;
  requiresControlConfirmation: boolean;
  service: { elapsedMinutes: number; durationMinutes: number } | null;
};
export type VehicleComponent = { kind: 'hull' } | { kind: 'siegeWeapon'; weaponId: string };
export type VehicleTarget = { vehicleId: string; component: VehicleComponent };
export type SiegeWeapon = {
  crew: number; armorClass: number; hitPoints: number; actionCycle: 'loadAimFire';
  attack: {
    modifier: number; normalRangeFeet: number; longRangeFeet: number; averageDamage: number;
    damage: { type: { target: string }; dice: { count: number; sides: number; bonus?: number } }[];
  };
};
export type EncounterVehicle = {
  id: string; name: string; disposition: 'enemy' | 'ally' | 'neutral'; hullHp: number;
  profile: {
    crewComplement: number; hull: { armorClass: number; hitPoints: number; damageThreshold: number };
    siegeWeapons: Record<string, SiegeWeapon>;
  };
  weapons: Record<string, { hp: number; preparation: { stage: 'empty' | 'loaded' } | { stage: 'aimed'; target: VehicleTarget } }>;
};
export type Encounter = {
  id: string;
  title: string;
  revision?: number;
  definitionId?: string;
  definitionRevision?: number;
  phase: keyof typeof combatPhases;
  mode: CombatMode;
  round: number;
  currentRow: string | null;
  rows: InitiativeRow[];
  participants: CombatParticipant[];
  vehicles?: EncounterVehicle[];
  createdObjects?: CreatedObjectCollection;
  mounted?: { riderId: string; mountId: string }[];
  suspendedCreatures?: CombatParticipant[];
  log?: LogEvent[];
  rollId?: string | null;
  legendaryEnds?: { id: string; name: string }[];
  helpSources?: HelpSource[];
  classicGrappleSources?: ClassicGrappleProfile[];
  help?: { id: string; helper: string; allies: string[]; scope: HelpScope; secret: boolean }[];
  legendaryWindow?: { id: string; participantId: string; name?: string } | null;
  suppressionSources?: SuppressionSource[];
  creatureActionDamage?: CreatureActionDamage[];
  creatureSphereEnds?: CreatureSphereEnd[];
  retaliations?: CreatureRetaliation[];
  hitReactions?: CreatureHitReaction[];
  retaliationAttackRolls?: RetaliationAttackRoll[];
  itemAttackReplacements?: { available: ItemReplacementSource[]; pending: ItemReplacementPending[] } | null;
  itemConditionCleansing?: ItemConditionCleansing[];
  boundCreatureCalls?: { calls: BoundCreatureCall[]; candidates: BoundCallCandidate[]; transfers?: BoundCallTransfer[] };
};
export type CreatedObjectMaterial = 'vegetable' | 'stone-or-crystal' | 'precious-metal' | 'gem' | 'adamantine-or-mithral';
export type CreatedObjectCollection = {
  casts: {castId: string; castRevision: number; name: string; cubeFeet: number; rangeFeet: number;
    profile: {materials: {id: CreatedObjectMaterial; durationMinutes: number}[]}}[];
  objects: {id: string; name: string; position: string; remainingMinutes: number; elapsedMinutes: number;
    state: 'available' | 'suppressed' | 'absent' | 'expired' | 'dispelled';
    suppressionSources: Record<string, 'absent' | 'suppressed'>;
    revision?: number; encounterId?: string | null; materialUse?: 'failsSpell'}[];
};
export type EncounterSummary = { id: string; title: string; round: number; endedAt: string };
export type CombatView = {
  mechanicsSuspended?: boolean;
  membershipEpoch: string; sessionId: string | null; definitions?: Definition[];
  concluded?: EncounterSummary[]; active: Encounter | null;
};
export type FightCommand = (kind: string, payload?: object, revision?: number, encounterId?: string) => Promise<boolean>;
