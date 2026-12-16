import type { ChoiceOption, ChoiceView, EntryRef, ReplacementView, SpellPurpose } from '../api';

export type SpellOption = ChoiceOption & {entry: EntryRef};
export type SpellRank = number | null;
export type SpellPool = {
  id: string;
  label: string;
  source: EntryRef;
  sourceName?: string;
  purpose?: SpellPurpose;
  choices: ChoiceView[];
};
type SpellTarget = {choice: ChoiceView; optionId: string};
type PoolCandidate = {
  option: SpellOption;
  selected?: SpellTarget;
  groups: ChoiceView[];
  targets: SpellTarget[];
  acquiredElsewhere: boolean;
};

const purposeLabels: Record<SpellPurpose, string> = {
  cantrips: 'Trucchetti da scegliere',
  book: 'Da aggiungere al libro',
  prepared: 'Da preparare',
  known: 'Conosciuti',
};

export function spellRankLabel(rank: SpellRank) {
  if (rank === 0) return 'Trucchetti';
  return rank === null ? 'Altri incantesimi' : `Incantesimi di ${rank}° livello`;
}

export function compareSpellRanks(left: SpellRank, right: SpellRank) {
  return (left ?? 10) - (right ?? 10);
}

export function spellPools(choices: readonly ChoiceView[], key: (entry: EntryRef) => string) {
  const pools = new Map<string, SpellPool>();
  const declared: ChoiceView[] = [];
  for (const choice of choices) {
    if (!choice.options.every(option => option.entry?.entryId.startsWith('spell.') && !option.pendingChoices?.length)) {
      declared.push(choice);
      continue;
    }
    const id = choice.selectionTrack
      ? JSON.stringify([key(choice.source), choice.selectionTrack, choice.spellSchoolChoice])
      : choice.id;
    if (!pools.has(id)) {
      pools.set(id, {
        id,
        label: choice.spellPurpose && !choice.spellSchoolChoice ? purposeLabels[choice.spellPurpose] : choice.label,
        purpose: choice.spellPurpose,
        source: choice.source,
        sourceName: choice.sourceName,
        choices: [],
      });
    }
    pools.get(id)?.choices.push(choice);
  }
  for (const pool of pools.values()) pool.choices.sort((a, b) => a.level - b.level);
  return {pools: [...pools.values()], declared};
}

export function poolCandidates(pool: SpellPool | undefined, choices: Record<string, string[]>,
  allChoices: readonly ChoiceView[], key: (entry: EntryRef) => string,
  effectiveReference?: (choiceId: string, option: SpellOption) => EntryRef) {
  const candidates = new Map<string, PoolCandidate>();
  const track = pool?.choices[0]?.selectionTrack;
  const taken = new Set<string>();
  if (track) {
    const activeIds = new Set(pool?.choices.map(choice => choice.id));
    for (const choice of allChoices) {
      if (choice.selectionTrack !== track || activeIds.has(choice.id)) continue;
      const selected = choices[choice.id] ?? [];
      for (const option of choice.options) {
        if (option.entry && option.available && selected.includes(option.id)) {
          taken.add(key(effectiveReference?.(choice.id, {...option, entry: option.entry}) ?? option.entry));
        }
      }
    }
  }
  for (const choice of pool?.choices ?? []) {
    const selected = choices[choice.id] ?? [];
    for (const option of choice.options) {
      if (!option.available || !option.entry) continue;
      const entryKey = key(option.entry);
      let candidate = candidates.get(entryKey);
      if (!candidate) {
        candidate = {option: {...option, entry: option.entry}, groups: [], targets: [], acquiredElsewhere: taken.has(entryKey)};
        candidates.set(entryKey, candidate);
      }
      candidate.groups.push(choice);
      const target = {choice, optionId: option.id};
      if (selected.includes(option.id)) candidate.selected = target;
      else if (!candidate.acquiredElsewhere && selected.length < choice.max) candidate.targets.push(target);
    }
  }
  return candidates;
}

export function replacementOptions(rule: ReplacementView, choiceId: string, old: ChoiceOption) {
  const restriction = rule.schoolRestriction;
  const unrestricted = !restriction || restriction.unrestrictedCandidates[choiceId]?.includes(old.id);
  return rule.options.filter(option =>
    option.id !== old.id &&
    (!option.entry || !old.entry || option.entry.entryId !== old.entry.entryId) &&
    (unrestricted || restriction.eligibleOptions.includes(option.id)));
}

export function choiceQuota(choices: readonly ChoiceView[], selections: Record<string, string[]>) {
  let maximum = 0;
  let selected = 0;
  let required = 0;
  for (const choice of choices) {
    const ids = selections[choice.id] ?? [];
    const count = choice.options.filter(option => option.available && ids.includes(option.id)).length;
    maximum += choice.max;
    selected += count;
    required += Math.max(0, choice.min - count);
  }
  return {maximum, selected, required};
}

function normalizedName(value: string) {
  return value.trim().normalize('NFD').replace(/\p{M}/gu, '').toLocaleLowerCase('it');
}

export function eligibleSpellOptions(options: readonly ChoiceOption[], query = ''): SpellOption[] {
  const match = normalizedName(query);
  return options.filter((option): option is SpellOption => Boolean(option.available && option.entry) &&
    (!match || normalizedName(option.name).includes(match))).sort((a, b) =>
    compareSpellRanks(a.spellLevel ?? null, b.spellLevel ?? null) || a.name.localeCompare(b.name, 'it'));
}

export function changeSpellSelection(choice: ChoiceView, selected: readonly string[], id: string) {
  if (selected.includes(id)) return selected.filter(value => value !== id);
  if (selected.length >= choice.max || !choice.options.some(option => option.id === id && option.available && option.entry)) {
    return undefined;
  }
  return [...selected, id];
}
