import type { Ability, AbilityMethod, ChoiceOption, Diagnostic } from './api';

export const abilityLabels = {
  str: 'Forza', dex: 'Destrezza', con: 'Costituzione', int: 'Intelligenza', wis: 'Saggezza', cha: 'Carisma',
} satisfies Record<Ability, string>;

export const abilityAbbreviations = {
  str: 'FOR', dex: 'DES', con: 'COS', int: 'INT', wis: 'SAG', cha: 'CAR',
} satisfies Record<Ability, string>;

export const abilityMethods = {
  'point-buy': 'Point buy', 'standard-array': 'Serie standard', 'physical-rolls': 'Dadi fisici',
} satisfies Record<AbilityMethod, string>;

export function abilityChoiceLabel(option: ChoiceOption) {
  if (!/^ability(?:[- ]|$)/i.test(option.name)) return option.name;
  const increases = (option.benefits ?? []).flatMap(({modifier}) => {
    if (!modifier || !modifier.stat.startsWith('ability.') || modifier.operation !== 'add' || modifier.value <= 0) return [];
    const ability = modifier.stat.slice('ability.'.length);
    if (!Object.hasOwn(abilityLabels, ability)) return [];
    return [`${abilityLabels[ability as Ability]} +${modifier.value}`];
  });
  if (increases.length) return increases.join(', ');
  return option.pendingChoices?.length ? 'Distribuisci gli aumenti' : option.name;
}

const diagnostics: Record<string, string> = {
  invalid_standard_array: 'Assegna ogni valore della serie standard una sola volta.',
  point_buy_budget_exceeded: 'I punteggi scelti superano il budget del point buy.',
  missing_species: 'Scegli una specie.',
  missing_background: 'Scegli un background.',
  missing_class: 'Scegli una classe.',
  missing_abilities: 'Assegna i punteggi di caratteristica.',
  invalid_choice_count: 'Completa il numero di scelte richieste.',
  duplicate_choice: 'Ogni opzione va scelta una sola volta.',
  prerequisite_not_met: 'Manca un prerequisito per questa scelta.',
};

export function diagnosticLabel(issue: Diagnostic) {
  return diagnostics[issue.code] ?? issue.message;
}

export function proficiencyLabel(key: string) {
  const match = /^(?:saving[.-]throw|save)[.:]?(str|dex|con|int|wis|cha)$/.exec(key);
  if (match) return `Tiro salvezza · ${abilityLabels[match[1] as Ability]}`;
  return key;
}

export function resourceLabel(resource: {key: string; spellLevel?: number | null}) {
  const die = /^hit-dice\.(d[1-9][0-9]*)$/.exec(resource.key);
  if (die) return `Dadi Vita · ${die[1]}`;
  if (!resource.spellLevel) return resource.key;
  return resource.key.includes('pact') ? `Slot del patto · livello ${resource.spellLevel}` : `Slot incantesimo · livello ${resource.spellLevel}`;
}
