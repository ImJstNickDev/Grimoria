import type { ChoiceOption, ChoiceView, EntryRef } from '../api';

export type SpellOption = ChoiceOption & {entry: EntryRef};

function normalizedName(value: string) {
  return value.trim().normalize('NFD').replace(/\p{M}/gu, '').toLocaleLowerCase('it');
}

export function eligibleSpellOptions(options: readonly ChoiceOption[], query = ''): SpellOption[] {
  const match = normalizedName(query);
  return options.filter((option): option is SpellOption => Boolean(option.available && option.entry) &&
    (!match || normalizedName(option.name).includes(match)));
}

export function changeSpellSelection(choice: ChoiceView, selected: readonly string[], id: string) {
  if (selected.includes(id)) return selected.filter(value => value !== id);
  if (selected.length >= choice.max || !choice.options.some(option => option.id === id && option.available && option.entry)) {
    return undefined;
  }
  return [...selected, id];
}
