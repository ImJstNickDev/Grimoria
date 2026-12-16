import type { AttackSource } from '../game/hp-model';

export const rollRevisionContext = Symbol('roll-revision');

export const rollTypes = {
  skill: 'Prova di abilità',
  ability: 'Prova di caratteristica',
  save: 'Tiro salvezza',
  initiative: 'Iniziativa',
  attack: 'Tiro per colpire',
  custom: 'Tiro personalizzato',
} as const;
export type RollKind = keyof typeof rollTypes;
export const advantages = { normal: 'Normale', advantage: 'Vantaggio', disadvantage: 'Svantaggio' } as const;
export type VehicleTerrain = 'land' | 'water';
export type VehicleSource = { releaseId: string; entryId: string; revision: number };
export type VehicleOptions = {
  sessionId: string | null;
  sources: { source: VehicleSource; name: string; manual: string; terrains: VehicleTerrain[] }[];
};
export type VehicleSelection = { key: string; terrain?: VehicleTerrain; confirmedSessionId?: string | null };
export const vehicleSourceKey = (source: VehicleSource) =>
  JSON.stringify([source.releaseId, source.entryId, source.revision]);
export const vehicleTerrains = { land: 'Terra', water: 'Acqua' } as const;

export type AttackTarget = { kind: 'character'; characterId: string }
  | { kind: 'creature'; encounterId: string; participantId: string };
export type AttackRedirect = {characterId: string; itemId: string; itemRevision: number;
  distanceFeet?: number; held: boolean; reactionConfirmed: boolean};
export const redirectReady = (value: AttackRedirect | undefined) =>
  !value || (value.held && value.reactionConfirmed && value.distanceFeet != null
    && Number.isInteger(value.distanceFeet) && value.distanceFeet >= 0 && value.distanceFeet <= 5);
export type MissileAttraction = {kind: 'noneInRange'}
  | {kind: 'nearby'; characterId: string; effectId: string; distanceFeet?: number};
export const missileAttractionReady = (value: MissileAttraction | undefined) =>
  !value || value.kind === 'noneInRange' || (value.distanceFeet != null
    && Number.isInteger(value.distanceFeet) && value.distanceFeet >= 0 && value.distanceFeet <= 10);
export type PhysicalGrip = { hands?: 1 | 2; mountedAtTable?: boolean; otherHandsAtTable?: 0 | 1 | 2 };
export type AttackContext = {
  target: AttackTarget;
  redirect?: AttackRedirect;
  weaponUse?: { itemId: string; itemRevision: number; held: boolean; armor?: number; grip?: PhysicalGrip;
    attackAction?: {pool: 'action' | 'actionSurge'; recordedAction?: string}};
  weaponGrip?: { itemId: string; itemRevision: number; grip: PhysicalGrip };
  attackMode?: 'melee' | 'ranged';
  attackSource?: Exclude<AttackSource, 'notAttack'>;
  missileAttraction?: MissileAttraction;
  targetShieldHeld?: boolean;
  withinFiveFeet?: boolean;
  attackerSeesTarget?: boolean;
  targetSeesAttacker?: boolean;
  grappleSource?: 'targetOnly' | 'another';
};
export type AttackCircumstances = Omit<AttackContext, 'target'>;
type ProjectedAttackContext = AttackContext & {
  contextualArmorClass?: { value: number; bonus: number };
  redirectedFrom?: AttackTarget;
  weaponBonus?: { remaining: number; damage?: number; armor: number };
};
export type PhysicalDie = {count: number; sides: number; sign: 'add' | 'subtract'};
export type RollPerson = ({ characterId: string; participantId?: never }
  | { participantId: string; characterId?: never }) & {
  name: string;
  revision: number;
  modifier: number | null;
  sheetRevision: number | null;
  status: 'pending' | 'answered' | 'cancelled' | 'expired';
  total: number | null;
  substitutedD20?: number;
  deliveredAt?: string | null;
  readAt?: string | null;
  suggestedSuccess?: boolean | null;
  mode?: keyof typeof advantages;
  bonusDice?: PhysicalDie[];
  physicalDice?: { token: string; dice: PhysicalDie[] };
  automaticFailure?: boolean;
  canResolveAttack?: boolean;
  helpId?: string;
  helpApplied?: boolean;
  attackOutcome?: 'miss' | 'hit' | 'critical';
  attackCriticalCause?: 'condition' | 'declared';
  canConfirmAutomaticFailure?: boolean;
  effectSave?: boolean;
  effectSaveOutcome?: 'ended' | 'retained' | null;
  canResolveEffectSave?: boolean;
  concentrationOutcome?: 'retained' | 'lost' | null;
  concentrationActive?: boolean;
  concentrationTrigger?: 'environment';
};
export type Roll = {
  id: string;
  kind: RollKind;
  stat: string | null;
  label: string;
  instructions: string;
  mode: keyof typeof advantages;
  dc?: number | null;
  publicDc: boolean;
  deadline: string | null;
  createdAt: string;
  reason?: 'concentration';
  attackContext?: ProjectedAttackContext;
  weaponDamageBonus?: number;
  attackTargetName?: string;
  sessionId: string | null;
  spellRecognition?: {canResolve?: boolean; success?: boolean | null; spellName?: string;
    spell?: import('../builder/api').EntryRef};
  recipients: RollPerson[];
};
