import { catalogName, referenceKey, type DerivedValue, type Sheet } from '../../builder/api';
import type { IconName } from '../../ui/Icon.svelte';
import { damageTypes } from '../hp-model';
import type { RuntimeFavorite, RuntimeResource } from '../runtime-api';
import { signed, type AbilityCode, type AttackFavorite, type CompanionAbility, type CompanionCheck, type CompanionEffect, type CompetenceGroup, type HeaderMetric, type Proficiency } from './model';

const abilities = [
  ['str', 'FOR', 'Forza'], ['con', 'COS', 'Costituzione'], ['dex', 'DES', 'Destrezza'],
  ['int', 'INT', 'Intelligenza'], ['wis', 'SAG', 'Saggezza'], ['cha', 'CAR', 'Carisma'],
] as const;
const skills: ReadonlyArray<readonly [string, AbilityCode, string]> = [
  ['acrobatics', 'DES', 'Acrobazia'], ['animal-handling', 'SAG', 'Addestrare Animali'], ['arcana', 'INT', 'Arcano'],
  ['athletics', 'FOR', 'Atletica'], ['stealth', 'DES', 'Furtività'], ['investigation', 'INT', 'Indagare'],
  ['deception', 'CAR', 'Inganno'], ['intimidation', 'CAR', 'Intimidire'], ['performance', 'CAR', 'Intrattenere'],
  ['insight', 'SAG', 'Intuizione'], ['medicine', 'SAG', 'Medicina'], ['nature', 'INT', 'Natura'],
  ['perception', 'SAG', 'Percezione'], ['persuasion', 'CAR', 'Persuasione'], ['sleight-of-hand', 'DES', 'Rapidità di Mano'],
  ['religion', 'INT', 'Religione'], ['survival', 'SAG', 'Sopravvivenza'], ['history', 'INT', 'Storia'],
];
const sizeLabels = [
  ['XS', 'Minuscola'], ['S', 'Piccola'], ['M', 'Media'], ['L', 'Grande'], ['XL', 'Enorme'], ['XXL', 'Mastodontica'],
] as const;
const proficiencyRanks: Record<string, Proficiency> = {none: 'none', half: 'half', proficient: 'full', expertise: 'double'};

type RuntimeValue = DerivedValue;
type Fact = { label: string; value: string };
export type StatDetail = {title: string; facts: Fact[]};

const number = new Intl.NumberFormat('it', {maximumFractionDigits: 2});
function unitValue(value: number, unit?: string | null) {
  if (unit === 'size-category') return sizeLabels[value]?.join(' — ') ?? number.format(value);
  // Feet are already established by the Compendium movement contract.
  const unitLabels: Record<string, string> = {ft: 'piedi', feet: 'piedi', m: 'm'};
  const suffix = unit && unitLabels[unit];
  return number.format(value) + (suffix ? ` ${suffix}` : '');
}
function movement(value?: RuntimeValue) {
  if (!value) return { text: '—', unit: undefined };
  if (value.unit === 'ft' || value.unit === 'feet' || !value.unit) return { text: number.format(value.value * .3), unit: 'm' };
  return { text: number.format(value.value), unit: value.unit };
}

export function sheetStatistics(sheet: Sheet | null) {
  const values: Record<string, RuntimeValue> = { ...sheet?.evaluation?.stats?.values, ...sheet?.runtimeStatistics?.values };
  const names = sheet?.references;
  const details: Record<string, StatDetail> = {};
  function detail(title: string, value: RuntimeValue | undefined, formatter: (value: number) => string = number.format): Fact[] {
    const facts: Fact[] = [];
    if (!value) return [{label: 'Valore', value: 'Non disponibile'}];
    facts.push({label: 'Valore effettivo', value: formatter(value.value)}, {label: 'Base', value: formatter(value.base)});
    for (const contribution of value.contributions) {
      const source = contribution.source && catalogName(contribution.source, [], names);
      const significance = value.unit === 'size-category' ? unitValue(contribution.amount, value.unit)
        : contribution.operation === 'add' ? signed(contribution.amount) : number.format(contribution.amount);
      facts.push({
        label: [contribution.description, source].filter(Boolean).join(' · '),
        value: contribution.applied ? significance : `${significance} · Non applicato`,
      });
    }
    if (value.overrideValue != null) facts.push({label: 'Correzione del Dungeon Master', value: formatter(value.overrideValue)});
    return facts;
  }
  function check(key: string, title: string, ability: AbilityCode): CompanionCheck {
    const value = values[key];
    const unverified = sheet?.runtimeStatistics?.unverifiedChecks?.includes(key);
    const facts = detail(title, value, signed);
    if (unverified) {
      if (value?.overrideValue == null) {
        facts[0] = {label: 'Valore di base', value: signed(value?.base)};
        facts.splice(1, 1);
      }
      facts.splice(1, 0, {label: 'Competenza', value: 'Non registrata sulla scheda'});
    }
    details[title] = {title, facts};
    return {
      name: title, ability, value: unverified ? value?.overrideValue ?? undefined : value?.value,
      proficiency: unverified ? 'unknown' : proficiencyRanks[sheet?.runtimeStatistics?.proficiencyRanks[key] ?? ''],
    };
  }
  const abilityRows: CompanionAbility[] = abilities.map(([key, code, label]) => {
    const score = values[`ability.${key}`];
    const modifier = values[`ability.${key}.modifier`];
    const facts = detail(label, score);
    if (modifier) facts.splice(1, 0, {label: 'Modificatore', value: signed(modifier.value)});
    details[label] = {title: label, facts};
    return { code, label, score: score?.value, modifier: modifier?.value };
  });
  const savingThrows = abilities.map(([key, code, label]) => check(`saving-throw.${key}`, `Tiro salvezza · ${label}`, code));
  const skillRows = skills.map(([key, code, label]) => check(`skill.${key}`, label, code));

  const armorPolicy = sheet?.evaluation?.armorClassPolicy;
  const armor = armorPolicy ? armorPolicy.appliedValue : values['armor.class']?.value;
  const speed = movement(values['movement.walk']);
  const size = values.size?.value;
  const definitions = [
    {key: 'armor.class', title: 'Classe Armatura', label: 'Classe Armatura', value: armor == null ? '—' : number.format(armor), icon: 'armor'},
    {key: 'initiative', title: 'Iniziativa', label: 'Iniziativa', value: signed(values.initiative?.value), icon: 'initiative'},
    {key: 'movement.walk', title: 'Velocità', label: 'Velocità', value: speed.text, unit: speed.unit, icon: 'speed'},
    {key: 'size', title: 'Taglia', label: 'Taglia', value: size == null ? '—' : sizeLabels[size]?.[0] ?? '—', icon: 'size'},
  ] as const;
  const metrics: HeaderMetric[] = definitions.map(({key, ...metric}) => {
    const value = values[key];
    const format = key === 'initiative' ? signed
      : key === 'size' ? (amount: number) => unitValue(amount, 'size-category')
      : (amount: number) => unitValue(amount, value?.unit ?? (key === 'movement.walk' ? 'ft' : undefined));
    const facts = detail(metric.title, value, format);
    if (key === 'armor.class' && armorPolicy) {
      facts[0] = {label: 'Valore effettivo', value: metric.value};
      if (armorPolicy.suggestedValue != null) facts.push({label: 'Valore suggerito', value: number.format(armorPolicy.suggestedValue)});
    }
    details[metric.title] = {title: metric.title, facts};
    return metric;
  });
  const proficiency = values['proficiency.bonus'];
  const passivePerception = values['perception.passive'];
  details['Bonus di competenza'] = { title: 'Bonus Competenza', facts: detail('Bonus Competenza', proficiency, signed) };
  const passiveUnverified = sheet?.runtimeStatistics?.unverifiedChecks?.includes('perception.passive');
  const passiveFacts = detail('Percezione Passiva', passivePerception);
  if (passiveUnverified) passiveFacts[0] = {label: 'Competenza in Percezione', value: 'Non registrata sulla scheda'};
  details['Percezione passiva'] = { title: 'Percezione Passiva', facts: passiveFacts };
  return {
    abilities: abilityRows, savingThrows, skills: skillRows, metrics, details,
    proficiency: proficiency?.value, passivePerception: passiveUnverified ? undefined : passivePerception?.value,
  };
}

export function sheetEffects(sheet: Sheet | null): CompanionEffect[] {
  return (sheet?.state.effects ?? []).map(effect => {
    const ref = effect.reference;
    const pin = ref && sheet?.references.find(entry => referenceKey(entry) === referenceKey(ref));
    return {
      id: effect.id, name: effect.name || pin?.name || 'Effetto', description: effect.description,
      source: pin ? [pin.sourceName ?? pin.packId, pin.packVersion].join(' · ') : 'Registrato sulla scheda',
      icon: 'effects', modifiers: [],
    };
  });
}

export function hitDice(resources: readonly RuntimeResource[]) {
  return resources.flatMap(resource => {
    const faces = /\bd(?:6|8|10|12)\b/i.exec(`${resource.key ?? ''} ${resource.name}`)?.[0]?.toLowerCase();
    return resource.kind === 'hitDie' && faces
      ? [{ id: resource.id, name: resource.name, faces, current: resource.current, maximum: resource.maximum }] : [];
  });
}

const damageIcons = Object.fromEntries(Object.keys(damageTypes).map(key => [key, `damage-${key}`])) as Record<keyof typeof damageTypes, IconName>;

export function offensiveFavorite(row: RuntimeFavorite): AttackFavorite {
  return {
    id: row.id, kind: row.kind, name: row.name, reference: row.reference,
    attackBonus: row.attackBonus == null ? undefined : signed(row.attackBonus),
    saveDc: row.saveDc,
    saveAbility: abilities.find(([key]) => key === row.saveAbility)?.[2],
    damage: row.damage.map(part => {
      const type = part.damageType as keyof typeof damageTypes;
      return {formula: part.formula, label: damageTypes[type] ?? '', icon: damageIcons[type] ?? 'damage-generic'};
    }),
  };
}

export function sheetCompetences(sheet: Sheet | null): CompetenceGroup[] {
  const groups = [
    {label: 'Armature', icon: 'armor', prefixes: ['armor', 'shield']},
    {label: 'Armi', icon: 'mastery', prefixes: ['weapon']},
    {label: 'Strumenti', icon: 'equipment', prefixes: ['tool', 'instrument', 'game']},
    {label: 'Lingue', icon: 'book-open', prefixes: ['language']},
  ] as const;
  const pins = new Map(sheet?.references.map(pin => [referenceKey(pin), pin]));
  const proficiencies = sheet?.evaluation?.stats?.proficiencies ?? [];
  return groups.map(group => ({
    ...group,
    entries: proficiencies.flatMap(proficiency => {
      const pin = proficiency.entry && pins.get(referenceKey(proficiency.entry));
      const key = pin?.proficiencyCategory ?? pin?.kind ?? proficiency.key.split(/[.:]/)[0];
      if (!group.prefixes.some(prefix => key.startsWith(prefix))) return [];
      const name = pin?.name ?? proficiency.key.split(/[.:]/).at(-1)?.replaceAll('-', ' ') ?? proficiency.key;
      const source = proficiency.sources.map(ref => catalogName(ref, [], sheet?.references)).join(' · ');
      return [{name, source}];
    }),
  }));
}
