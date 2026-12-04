import type { Ability, AbilityMethod, ChoiceOption, Diagnostic } from './api';

export const abilityLabels = {
  str: 'Forza', dex: 'Destrezza', con: 'Costituzione', int: 'Intelligenza', wis: 'Saggezza', cha: 'Carisma',
} satisfies Record<Ability, string>;

export const abilityAbbreviations = {
  str: 'FOR', dex: 'DES', con: 'COS', int: 'INT', wis: 'SAG', cha: 'CAR',
} satisfies Record<Ability, string>;

export const skillLabels = [
  ['acrobatics', 'DES', 'Acrobazia'], ['animal-handling', 'SAG', 'Addestrare Animali'], ['arcana', 'INT', 'Arcano'],
  ['athletics', 'FOR', 'Atletica'], ['stealth', 'DES', 'Furtività'], ['investigation', 'INT', 'Indagare'],
  ['deception', 'CAR', 'Inganno'], ['intimidation', 'CAR', 'Intimidire'], ['performance', 'CAR', 'Intrattenere'],
  ['insight', 'SAG', 'Intuizione'], ['medicine', 'SAG', 'Medicina'], ['nature', 'INT', 'Natura'],
  ['perception', 'SAG', 'Percezione'], ['persuasion', 'CAR', 'Persuasione'], ['sleight-of-hand', 'DES', 'Rapidità di Mano'],
  ['religion', 'INT', 'Religione'], ['survival', 'SAG', 'Sopravvivenza'], ['history', 'INT', 'Storia'],
] as const;

export const abilityMethods = {
  'point-buy': 'Point buy', 'standard-array': 'Serie standard', 'physical-rolls': 'Dadi fisici',
} satisfies Record<AbilityMethod, string>;

export function abilityIncreaseLabel(modifier: ChoiceOption['benefits'][number]['modifier']) {
  if (!modifier || !modifier.stat.startsWith('ability.') || modifier.operation !== 'add' || modifier.value <= 0) return;
  const ability = modifier.stat.slice('ability.'.length);
  if (!Object.hasOwn(abilityLabels, ability)) return;
  return `${abilityLabels[ability as Ability]} +${modifier.value}`;
}

export function abilityGroupLabel(label: string) {
  return /^ability(?:[- ]|$)/i.test(label) ? 'Aumenti di caratteristica' : label;
}

export function abilityChoiceLabel(option: ChoiceOption) {
  if (option.entry || option.label || !/^(?:ability|allocation)(?:[- ]|$)/i.test(option.name)) return option.name;
  const increases = (option.benefits ?? []).map(({modifier}) => abilityIncreaseLabel(modifier)).filter(Boolean);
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
  duplicate_proficiency: 'Competenza già acquisita.',
  duplicate_choice: 'Ogni opzione va scelta una sola volta.',
  prerequisite_not_met: 'Manca un prerequisito per questa scelta.',
};

export function diagnosticLabel(issue: Diagnostic) {
  const count = issue.count ?? 1;
  if (issue.code === 'grant_unavailable' && count > 1) {
    return unavailableGrantsLabel(count);
  }
  return diagnostics[issue.code] ?? issue.message;
}

function unavailableGrantsLabel(count: number) {
  return `${count} benefici non disponibili. Il Dungeon Master può verificare i manuali attivi.`;
}

export function wizardIssueLabels(issues: Diagnostic[]) {
  const missingGrants = issues.filter(issue => issue.code === 'grant_unavailable');
  const count = missingGrants.reduce((total, issue) => total + (issue.count ?? 1), 0);
  const labels = new Set(issues.filter(issue => issue.code !== 'grant_unavailable').map(diagnosticLabel));
  if (count > 1) labels.add(unavailableGrantsLabel(count));
  else if (missingGrants[0]) labels.add(diagnosticLabel(missingGrants[0]));
  return [...labels];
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
