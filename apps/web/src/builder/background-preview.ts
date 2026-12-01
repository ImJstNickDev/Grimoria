import type { CatalogDetail } from '../catalog/api';
import type { Ability } from './api';
import { isLegacyKitPath } from './draft-session.ts';
import { abilityLabels } from './labels.ts';

export function backgroundTargetCategory(kind: string | undefined) {
  if (kind === 'feat') return 'feat';
  if (kind && ['proficiency', 'skill', 'language', 'tool'].includes(kind)) return 'proficiency';
  if (kind && ['item', 'equipment', 'weapon', 'armor', 'shield', 'magic-item', 'currency'].includes(kind)) return 'equipment';
  return 'associated';
}

const category = () => ({granted: new Set<string>(), alternatives: new Set<string>(), hasChoice: false});

export function backgroundAlternatives({alternatives, granted}: ReturnType<typeof category>) {
  const distinct = [...alternatives].filter(name => !granted.has(name));
  return {visible: distinct.slice(0, 3), more: distinct.slice(3)};
}

function object(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

function objects(value: unknown) {
  return Array.isArray(value) ? value.map(object) : [];
}

export function declaredBackgroundBenefits({data, links}: Pick<CatalogDetail, 'data' | 'links'>) {
  const categories = {feat: category(), proficiency: category(), equipment: category(), associated: category()};
  const abilities = new Set<string>();
  const allowedNames = new Map(links?.map(({target, name}) => [target, name]));

  function linkedBenefit(reference: unknown, alternative: boolean) {
    const {target} = object(reference);
    if (typeof target !== 'string') return;
    const name = allowedNames.get(target);
    if (!name) return;
    const row = categories[backgroundTargetCategory(target.split('.')[0])];
    if (alternative) {
      row.alternatives.add(name);
      row.hasChoice = true;
    } else {
      row.granted.add(name);
    }
  }

  function increaseFrom(value: unknown) {
    const {stat, operation, value: amount, condition} = object(value);
    if (typeof stat === 'string' && stat.startsWith('ability.') && operation === 'add'
      && typeof amount === 'number' && amount > 0 && condition == null) {
      abilities.add(stat.slice('ability.'.length));
    }
  }

  for (const increase of objects(data.abilityOptions)) {
    if (typeof increase.increase !== 'number' || increase.increase <= 0 || !Array.isArray(increase.abilities)) continue;
    for (const ability of increase.abilities) {
      if (typeof ability === 'string') abilities.add(ability);
    }
  }
  for (const modifier of objects(data.modifiers)) increaseFrom(modifier);
  for (const reference of [...objects(data.equipment), ...objects(data.feats), ...objects(data.traits)]) {
    linkedBenefit(reference, false);
  }

  // Only the Compendium's already authorized choice tree enters this preview.
  function readChoices(row: Record<string, unknown>, alternative: boolean, kit: boolean) {
    linkedBenefit(row.entry, alternative);
    for (const grant of objects(row.grants)) {
      linkedBenefit(grant.entry, alternative);
      if (grant.kind === 'modifier') increaseFrom(grant.modifier);
      if (kit && grant.kind === 'rule') categories.equipment.hasChoice = true;
    }
    for (const choice of objects(row.choices)) {
      const {kind} = object(choice.selection);
      if (kind === 'skillExpertise' || kind === 'weaponMastery') categories.proficiency.hasChoice = true;
      const equipment = kit || choice.step === 'equipment' || choice.equipment === true
        || (typeof choice.id === 'string' && isLegacyKitPath(choice.id));
      for (const option of objects(choice.options)) readChoices(option, true, equipment);
    }
  }

  readChoices(data, false, false);
  return {
    ...categories,
    abilities: (Object.keys(abilityLabels) as Ability[]).filter(ability => abilities.has(ability)),
  };
}
