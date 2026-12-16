import type { PhysicalDie } from '../narrative/rolls';
export const damageTypes = {
  generic: 'Generico', acid: 'Acido', bludgeoning: 'Contundente', radiant: 'Radioso',
  force: 'Forza', cold: 'Freddo', fire: 'Fuoco', lightning: 'Fulmine', necrotic: 'Necrotico',
  piercing: 'Perforante', psychic: 'Psichico', slashing: 'Tagliente', thunder: 'Tuono', poison: 'Veleno',
} as const;
export type DamageType = keyof typeof damageTypes;
export const damageTypeKeys = Object.keys(damageTypes) as DamageType[];
export const ruleModes = {manual: 'Manuale', assisted: 'Assistita', automatic: 'Automatica'} as const;
export type RuleMode = keyof typeof ruleModes;
export const defenseKinds = {immunity: 'Immunità', resistance: 'Resistenza', vulnerability: 'Vulnerabilità'} as const;
export type DefenseKind = keyof typeof defenseKinds;
export const defenseKindKeys = Object.keys(defenseKinds) as DefenseKind[];
export type Defense = {type: 'all' | Exclude<DamageType, 'generic'>; kind: DefenseKind; applicability: 'always' | 'table'};
export const attackSources = {
  rangedWeapon: 'Attacco con arma a distanza',
  meleeWeapon: 'Attacco con arma da mischia, anche lanciata',
  spellAttack: 'Attacco con incantesimo',
  otherAttack: 'Altro attacco',
  notAttack: 'Danno senza attacco',
} as const;
export type AttackSource = keyof typeof attackSources;
export const attackSourceKeys = Object.keys(attackSources) as AttackSource[];
export const targetLightLabels = {bright: 'Luce intensa', dim: 'Luce fioca', darkness: 'Oscurità'} as const;
export type TargetLight = keyof typeof targetLightLabels;
export const targetLightKeys = Object.keys(targetLightLabels) as TargetLight[];
export type DamageContextFields = {
  sourceMagic: boolean;
  silvered: boolean;
  adamantine: boolean;
  targetLight: boolean;
};
type ShieldRevision = {itemId: string; itemRevision: number};
export type DamageProvenance = {
  attackSource?: AttackSource;
  magical?: boolean;
  silvered?: boolean;
  adamantine?: boolean;
  targetLight?: TargetLight;
  heldShield?: ShieldRevision & {held: boolean};
};

export function visibleDamageAttestations(source: AttackSource | undefined, context?: DamageContextFields) {
  const material = source !== 'notAttack' && source !== 'spellAttack';
  return {
    magical: source !== 'spellAttack' && (!!context?.sourceMagic || !!source && source !== 'notAttack'),
    silvered: material && !!context?.silvered,
    adamantine: material && !!context?.adamantine,
    targetLight: !!context?.targetLight,
  };
}

export function damageProvenance(value: DamageProvenance, context?: DamageContextFields,
    fixedSource?: AttackSource, shield?: ShieldRevision): DamageProvenance {
  const attackSource = fixedSource ?? value.attackSource;
  const visible = visibleDamageAttestations(attackSource, context);
  const held = value.heldShield;
  return {
    attackSource, magical: visible.magical ? value.magical : undefined,
    silvered: visible.silvered ? value.silvered : undefined,
    adamantine: visible.adamantine ? value.adamantine : undefined,
    targetLight: visible.targetLight ? value.targetLight : undefined,
    heldShield: attackSource === 'rangedWeapon' && held && shield?.itemId === held.itemId
      && shield.itemRevision === held.itemRevision ? held : undefined,
  };
}

export const maxHitPoints = 4_294_967_295;
export type HitPointValues = {current: number; maximum: number; temporary: number};
export type LifeState = {
  state: 'healthy' | 'dying' | 'stable' | 'pending' | 'finalized';
  successes: number;
  failures: number;
};
export type VitalsState = {view: HitPointView | null; ready: boolean; problem: string};
export type HitPointContext = {revision: number; sessionId: string | null; membershipEpoch: string};
export type HitPointView = HitPointContext & {
  hitPoints: HitPointValues;
  mode: RuleMode;
  life: LifeState;
  deathSavePhysicalDice?: { token: string; dice: PhysicalDie[] };
  capabilities: {
    editCurrent: boolean;
    applyHealing: boolean;
    applyDamage: boolean;
    editMaximum: boolean;
    editTemporary: boolean;
    grantTemporary: boolean;
    configureRules: boolean;
    overrideDamage: boolean;
    recordDeathSave: boolean;
    correctDeathSaves: boolean;
  };
  defenses?: Defense[];
  rangedWeaponShields?: (ShieldRevision & {name: string})[];
  resurrection?: {maximum: number; exhaustionLevelAfter?: number | null; blockedByExhaustion?: boolean};
};
export type DamageBasis = 'original' | 'final';
export type DamageCommand = {
  kind: 'damage';
  basis: DamageBasis;
  parts: {type: DamageType; amount: number}[];
  confirmAssisted?: boolean;
  critical?: boolean;
  overrideFinal?: number[];
  provenance?: DamageProvenance;
};
export type HitPointOperation = DamageCommand
  | {kind: 'setCurrent'; current: number}
  | {kind: 'setMaximum'; maximum: number}
  | {kind: 'setTemporary'; temporary: number}
  | {kind: 'heal'; amount: number}
  | {kind: 'grantTemporary'; amount: number; replace: boolean}
  | {kind: 'deathSave'; natural: number; total: number; expectedPhysicalDice?: string}
  | {kind: 'correctDeathSaves'; successes: number; failures: number; stable: boolean}
  | {kind: 'configureRules'; mode: RuleMode; defenses: Defense[]};
export type DamageResolution = {
  damageType: Exclude<DamageType, 'generic'> | null;
  originalAmount: number | null;
  finalAmount: number;
  appliedDefenses: DefenseKind[];
};
export type HitPointResolution = {
  before: HitPointValues;
  after: HitPointValues;
  parts: DamageResolution[];
  totalDamage: number;
  absorbedTemporary: number;
  excessDamage: number;
  healingPrevented?: boolean;
};
export type HitPointPreview = {revision: number; requiresConfirmation: boolean; life: LifeState; resolution: HitPointResolution | null;
  phase?: {name: string; restoredHp: number} | null};
export type PreparedOperation = HitPointContext & {operation: HitPointOperation};
export type SpellSaveOutcome = 'failed' | 'succeeded';
export type CastResultLink = {
  castId: string; resultIndex: number; reportedTotal: number; castRevision?: number; saveOutcome?: SpellSaveOutcome;
};
export type HitPointResult = {revision: number; commandId: string; eventId: string; life?: LifeState; resolution: HitPointResolution | null};
export type DamageDraftPart = {type: DamageType; amount?: number; finalAmount?: number};

export function hpInteger(value: unknown, min = 0): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= min && value <= maxHitPoints;
}

export function damageDraft(basis: DamageBasis, rows: DamageDraftPart[], override: boolean): DamageCommand | null {
  const parts: DamageCommand['parts'] = [];
  const overrideFinal: number[] = [];
  if (!rows.length || (override && basis !== 'original')) return null;
  for (const {type, amount, finalAmount} of rows) {
    if (!hpInteger(amount) || parts.some(part => part.type === type)) return null;
    if (override) {
      if (!hpInteger(finalAmount)) return null;
      overrideFinal.push(finalAmount);
    }
    parts.push({type, amount});
  }
  return {kind: 'damage', basis, parts, ...(override ? {overrideFinal} : {})};
}

export function sameHitPointContext(previous: HitPointContext, current: HitPointContext) {
  return previous.revision === current.revision && previous.sessionId === current.sessionId &&
    previous.membershipEpoch === current.membershipEpoch;
}

export function prepareHitPointOperation({revision, sessionId, membershipEpoch}: HitPointContext, operation: HitPointOperation): PreparedOperation {
  return {revision, sessionId, membershipEpoch, operation};
}

export function previewMatches(prepared: PreparedOperation, current: HitPointContext, operation: HitPointOperation | null) {
  return operation !== null && sameHitPointContext(prepared, current) &&
    JSON.stringify(prepared.operation) === JSON.stringify(operation);
}
