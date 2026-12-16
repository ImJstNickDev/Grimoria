import { referenceKey } from '../../builder/api';
import type { CastMode, CastOption, CastRecord, CastResultKind, MagicRoll, MagicTime, MaterialTiming, SpellComponents, SpellReactionTrigger } from './api';

const modes: Record<CastMode, string> = {
  cantrip: 'Trucchetto', ritual: 'Rituale', slot: 'Slot', pact: 'Magia del Patto', resource: 'Capacità', item: 'Oggetto', dmException: 'Eccezione del Dungeon Master',
};

const statuses: Record<CastRecord['status'], string> = {
  prepared: 'Bozza', casting: 'Lancio in corso', delayed:'Lancio ritardato', announced: 'In attesa di risoluzione', confirmed: 'Lanciato al tavolo', resolved: 'Risultato comunicato',
  interrupted: 'Interrotto', cancelled: 'Annullato',
};

export const castMode = (mode: CastMode) => modes[mode];
export const castStatus = (status: CastRecord['status']) => statuses[status];
export const castRank = (rank: number) => rank > 0 ? `${rank}° livello` : 'Trucchetto';
export const signed = (number: number) => number < 0 ? `−${-number}` : `+${number}`;

export function castOptionKey(choice: Pick<CastOption, 'source' | 'mode' | 'level' | 'resourceId' | 'itemId' | 'grantChoiceId' | 'castingTimeVariant'>) {
  return JSON.stringify([
    referenceKey(choice.source), choice.mode, choice.level, choice.resourceId,
    choice.itemId, choice.grantChoiceId ?? null, choice.castingTimeVariant ?? null,
  ]);
}

export function castSourceKey(choice: Pick<CastOption, 'source' | 'itemId' | 'grantChoiceId'>) {
  return JSON.stringify([referenceKey(choice.source), choice.itemId, choice.grantChoiceId ?? null]);
}

export function castOptionLabel(option: CastOption) {
  return option.mode === 'cantrip' ? 'Trucchetto' : `${castMode(option.mode)} · ${castRank(option.level)}`;
}

export function castRoll(roll: MagicRoll) {
  return `${roll.count}d${roll.sides}${roll.bonus ? ` ${signed(roll.bonus)}` : ''}`;
}

export function rollBounds(roll: MagicRoll | null): [number, number] {
  return roll ? [roll.count + roll.bonus, roll.count * roll.sides + roll.bonus] : [-100_000, 100_000];
}

export function castingTerms(components: SpellComponents) {
  return [components.verbal && 'V', components.somatic && 'S', components.material && 'M'].filter(Boolean).join(', ');
}

export function magicPoints(amount: number) {
  return `${amount} ${amount === 1 ? 'punto' : 'punti'}`;
}

export const materialTiming = {
  effectEnd: 'al termine dell’effetto',
  laterUse: 'al successivo utilizzo',
  sequenceCompletion: 'all’ultimo lancio della sequenza',
} satisfies Record<MaterialTiming,string>;

const timeWords: Record<string, [string, string]> = {
  action: ['azione', 'azioni'], 'bonus-action': ['azione bonus', 'azioni bonus'],
  reaction: ['reazione', 'reazioni'], round: ['round', 'round'], turn: ['turno', 'turni'],
  minute: ['minuto', 'minuti'], hour: ['ora', 'ore'], day: ['giorno', 'giorni'],
};

export function castTime(value: MagicTime | null | undefined) {
  if (!value) return '';
  const {amount = 1, unit, kind} = value;
  if (unit && timeWords[unit]) return `${amount} ${timeWords[unit][amount === 1 ? 0 : 1]}`;
  if (unit === 'special') return value.trigger ?? 'Speciale';
  if (kind === 'instantaneous') return 'Istantanea';
  if (kind === 'until-dispelled') return 'Fino a dissoluzione';
  if (kind === 'until-ended') return 'Fino al termine';
  return '';
}

export function spellAbility(key: string) {
  return ({
    strength: 'Forza', dexterity: 'Destrezza', constitution: 'Costituzione',
    intelligence: 'Intelligenza', wisdom: 'Saggezza', charisma: 'Carisma',
    str: 'Forza', dex: 'Destrezza', con: 'Costituzione', int: 'Intelligenza', wis: 'Saggezza', cha: 'Carisma',
  } as Record<string, string>)[key] ?? key;
}

export const reactionTriggers = {
  incomingAttack: 'Attacco in arrivo',
  magicMissile: 'Dardo Incantato',
  observedCast: 'Lancio osservato',
} satisfies Record<SpellReactionTrigger, string>;

export const resultKinds = {
  damage: 'Danno dichiarato', healing: 'Cura dichiarata', attackTotal: 'Totale per colpire',
  saveTotal: 'Totale del tiro salvezza', quantity: 'Risultato fisico',
} satisfies Record<CastResultKind, string>;
