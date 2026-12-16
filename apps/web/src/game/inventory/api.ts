import { campaignPath } from '../../campaigns/api';
import type { Coin, EntryRef } from '../../builder/api';
import { api } from '../../ui/api';
import type { HitPointContext } from '../hp-model';

export const coins: { id: Coin; label: string; short: string }[] = [
  { id: 'pp', label: 'Platino', short: 'MP' },
  { id: 'gp', label: 'Oro', short: 'MO' },
  { id: 'ep', label: 'Electrum', short: 'ME' },
  { id: 'sp', label: 'Argento', short: 'MA' },
  { id: 'cp', label: 'Rame', short: 'MR' },
];
export type Wallet = Partial<Record<Coin, number>>;
export const number = new Intl.NumberFormat('it-IT');
export function coinSummary(wallet: Wallet = {}) {
  return (
    coins
      .filter((c) => wallet[c.id])
      .map((c) => number.format(wallet[c.id]!) + ' ' + c.short)
      .join(' · ') || '0'
  );
}
export type SecretField = 'text' | 'name' | 'description' | 'reference' | 'mechanics' | 'charges';
export type Secret = { field: SecretField; label: string; value?: string };
export type ItemInput = {
  name?: string;
  description?: string;
  reference?: EntryRef;
  mechanics?: { kind: string; data: Record<string, unknown> };
  initialCharges?: number;
  secrets?: Secret[];
};
export type RewardKind = 'grantItem' | 'grantCoins' | 'revealProperty';
export type Reward = {
  kind: RewardKind;
  item?: ItemInput;
  quantity?: number;
  distribution?: 'each' | 'total';
  reason?: string;
  coins?: Wallet;
  itemId?: string;
  propertyId?: string;
};
export function blankReward(kind: RewardKind): Reward {
  if (kind === 'grantItem') return { kind, item: { name: '' }, quantity: 1, reason: '' };
  return kind === 'grantCoins' ? { kind, coins: { gp: 1 }, reason: '' } : { kind };
}
export function rewardLabel(r: Reward & { propertyLabel?: string }) {
  if (r.kind === 'grantCoins') return coinSummary(r.coins);
  if (r.kind === 'revealProperty')
    return [r.item?.name, r.propertyLabel || 'Rivelazione di una proprietà'].filter(Boolean).join(' · ');
  return (r.item?.name || 'Oggetto del Compendium') + ' × ' + number.format(r.quantity ?? 1);
}
export type Recipient = { id: string; name: string; characterId?: string };
export type Property = {
  id?: string;
  label: string;
  value?: string;
  field?: SecretField;
  revealedTo?: string[];
};
export type Charge = { current: number | null; maximum: number };
export type WeaponOption = {
  ability: string;
  attackMode: string;
  grip: string;
  attackBonus: number | null;
  damage: { formula: string; damageType: string }[];
  available: boolean;
  requiredHands?: 1 | 2;
};
export type Weapon = {
  abilities: string[];
  proficient: boolean | null;
  attackBonus: number | null;
  damage: { formula: string; damageType: string }[];
  reachFeet?: number;
  options?: WeaponOption[];
  properties: { name: string; reference: EntryRef; description?: string }[];
  mastery: { name: string; reference: EntryRef; description?: string } | null;
  rangeFeet: number | null;
  longRangeFeet: number | null;
  allocation?: { total: number; armor: number | null; held: boolean; trigger: 'firstAttackOnOwnTurn' | 'attackAction' } | null;
  gripRequirement?: { hands: 2; whileMounted?: 1 } | null;
  gripAttackMode?: 'melee' | 'ranged' | null;
  minimumHands?: 1 | 2 | null;
  otherHandsUnverified?: boolean;
};
export type Gear = {
  weapon?: Weapon;
  attackRedirection?: boolean;
  chargeReconciliationRequired?: boolean;
  magicallySuppressed?: boolean;
  kind?: string;
  equipped?: boolean;
  attuned?: boolean;
  canAttestItemCurse?: boolean;
  canEquip?: boolean;
  requiresAttunement?: boolean;
  charges?: Charge;
  canUse?: boolean;
  healingRoll?: { count: number; sides: number; bonus: number };
  restoresSpellSlot?: boolean;
  attunementRestId?: string;
  attunementRequirement?: string;
  attunementEligible?: boolean;
  requiresConfirmation?: boolean;
  recharge?: string;
  timedItemEffect?: {
    timing: 'action' | 'bonusAction';
    presence: 'touch' | 'held' | 'worn';
    durationRounds: 1 | 10;
    available: boolean;
    canDismiss: boolean;
    activeEffectId: string | null;
    pendingDawn: boolean;
    dawnOccurrence: number;
    expectedTurn: { encounterId: string; participantId: string; actionRevision: number } | null;
  };
  rechargeEvent?: {
    event: 'dawn' | 'daily';
    lastOccurrence: number;
    available: boolean;
  } & (
    | { roll: { count: number; sides: number; bonus: number }; minimum: number; maximum: number }
    | { amount: number }
  );
  lastChargeResolution?: {
    sides: number | null;
    table: boolean;
    tableRollTrigger: number | null;
    recovery?: { roll: { count: number; sides: number; bonus: number }; trigger: number; minimum: number; maximum: number };
  };
  chargesDisabled?: boolean;
  spellbookStudy?: {
    class: EntryRef;
    className: string;
    removals: StudySpell[];
    candidates: StudySpell[];
  }[];
  spellbookRecording?: SpellbookRecording | null;
  warnings?: string[];
};
type StudySpell = { reference: EntryRef; name: string; spellLevel: number };
export type SpellbookCopyMode = 'copy' | 'backup';
export type SpellbookCopyOption = Omit<StudySpell, 'reference'> & {
  sourceItemId: string;
  sourceItemRevision: number;
  sourceName: string;
  spell: EntryRef;
  mode: SpellbookCopyMode;
  minutes: number;
  cost: Wallet;
  walletAffordable: boolean;
};
export type SpellbookRecording = {
  class: EntryRef;
  canCopy: boolean;
  copiedSpells: StudySpell[];
  options: SpellbookCopyOption[];
};
export type SpellbookCopyPayment = { kind: 'wallet' } | { kind: 'attestedMaterials'; reason: string };
export type SpellbookCopyOperation = {
  kind: 'copySpellbookSpell';
  itemId: string;
  expectedItemRevision: number;
  sourceItemId: string;
  expectedSourceItemRevision: number;
  class: EntryRef;
  spell: EntryRef;
  completedMinutes: number;
  confirmed: true;
  payment: SpellbookCopyPayment;
};
export type Item = {
  details?: {
    origin: { kind: string; label: string };
    weightLb?: number;
    weightWhen?: 'full';
    value?: { amount: number; denomination: Coin; period?: 'day' };
  };
  apparentName?: string;
  apparentDescription?: string;
  id: string;
  revision: number;
  quantity: number;
  name: string;
  description: string;
  reference?: EntryRef;
  fixedPackage?: true;
  properties: Property[];
  gear?: Gear;
};
export type Offer = {
  id: string;
  available?: boolean;
  revision: number;
  status: string;
  direction: 'incoming' | 'outgoing';
  counterpartyName: string;
  item: { name: string; description: string };
  quantity: number;
  reason?: string;
};
export type Deposit = {
  id: string;
  revision: number;
  name?: string;
  description?: string;
  context: string;
  available: boolean;
  audience?: string;
  recipientIds?: string[];
  items: Item[];
  coins?: Wallet;
  canReturn: boolean;
};
export type Cap = 'wallet' | 'transferCoins' | 'offer' | 'drop' | 'pickup' | 'equip' | 'attune' | 'use';
export type Inventory = HitPointContext & {
  isDm: boolean;
  capabilities: Record<Cap, boolean>;
  wallet: Wallet;
  items: Item[];
  recipients: Recipient[];
  offers: Offer[];
  deposits: Deposit[];
  identifiedItems: { id: string; name: string; properties: Property[] }[];
  attunement?: { current: number; maximum: number; reason?: string; restId?: string };
  ledger: { eventId: string; kind: string; reason: string; before: Wallet; after: Wallet }[];
};
export type Op = { kind: string; [field: string]: unknown };
export type Preview = {
  before?: Wallet;
  after?: Wallet;
  allocations?: { recipientId: string; name?: string; reward: Reward }[];
  changes?: { kind: string; after: ItemChange }[];
};
export type ItemChange = {
  charges?: Charge & { lastCharge?: string };
  lastCharge?: string;
  itemId?: string;
  quantity?: number;
  components?: { name: string; quantity: number }[];
  copyQuote?: SpellbookCopyDetails;
  _dmDetails?: Omit<ItemChange, '_dmDetails'>;
};
export type SpellbookCopyDetails = {
  sourceItemId: string;
  spell: EntryRef;
  mode: SpellbookCopyMode;
  minutes: number;
  completedMinutes: number;
  cost: Wallet;
  payment: SpellbookCopyPayment['kind'];
};
export type Result = {
  commandId: string;
  revision: number;
  preflight?: Preview;
  itemId?: string;
  offerId?: string;
  depositId?: string;
};
export const pathFor = (campaign: string, character: string) =>
  campaignPath(campaign) + '/characters/' + encodeURIComponent(character) + '/inventory';
export function readInventory(campaign: string, character: string, signal: AbortSignal) {
  return api<Inventory>(pathFor(campaign, character), { signal });
}
export type Intent = {
  protocolVersion: 1;
  commandId: string;
  expectedRevision: number;
  expectedMembershipEpoch: string;
  expectedSessionId: string | null;
  operation: Op;
};
export function submit(
  campaign: string,
  character: string,
  intent: Intent,
  preview: boolean,
  signal: AbortSignal,
) {
  return api<Result>(pathFor(campaign, character) + (preview ? '/preflight' : ''), {
    method: 'POST',
    body: intent,
    signal,
  });
}
