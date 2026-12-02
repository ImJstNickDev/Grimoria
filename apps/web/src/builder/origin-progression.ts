import type { BuildInput, ChoiceView, EntryRef } from './api';
import type { CatalogDetail, CatalogLink } from '../catalog/api';

export function sameEntry(left: EntryRef | null | undefined, right: EntryRef | null | undefined) {
  return !!left && !!right && left.entryId === right.entryId && left.packId === right.packId
    && left.packVersion === right.packVersion && left.revision === right.revision;
}

function removeChoiceBranches(choices: BuildInput['choices'], groups: readonly ChoiceView[], removed: Set<string>) {
  if (!removed.size) return;
  const children = new Map<string, string[]>();
  for (const {id, parentChoiceId} of groups) {
    if (!parentChoiceId) continue;
    const siblings = children.get(parentChoiceId);
    if (siblings) siblings.push(id);
    else children.set(parentChoiceId, [id]);
  }
  for (const id of removed) {
    delete choices[id];
    for (const child of children.get(id) ?? []) removed.add(child);
  }
}

export function withOrigin(build: BuildInput, field: 'species' | 'background', reference: EntryRef | undefined,
  groups: readonly ChoiceView[]) {
  const previous = build[field];
  if (sameEntry(previous, reference)) return build;
  const choices = {...build.choices};
  const removed = new Set(groups.filter(group => sameEntry(group.source, previous)).map(group => group.id));
  removeChoiceBranches(choices, groups, removed);
  const updated = {...build, [field]: reference, choices};
  if (field === 'background') {
    delete updated.originAbilityAllocation;
    delete updated.originAbilityTokens;
  }
  return updated;
}

export function withLineage(build: BuildInput, id: string, selected: string[], groups: readonly ChoiceView[]) {
  const choices = {...build.choices, [id]: selected};
  const removed = new Set(groups.flatMap(group =>
    group.parentChoiceId === id && group.parentOptionId && !selected.includes(group.parentOptionId) ? [group.id] : []));
  removeChoiceBranches(choices, groups, removed);
  return {...build, choices};
}

export function isMulticlass(classes: EntryRef[]) {
  return classes.some(reference => !sameEntry(reference, classes[0]));
}

export function classAllocations(classes: EntryRef[], targetLevel: number, multiclass: boolean, initial?: EntryRef) {
  if (multiclass) return classes.slice(0, targetLevel);
  const reference = initial ?? classes[0];
  return reference ? Array.from({length: targetLevel}, () => reference) : [];
}

type DataRecord = Record<string, unknown>;

function record(value: unknown): DataRecord {
  return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as DataRecord : {};
}

function records(value: unknown) {
  return Array.isArray(value) ? value.map(record) : [];
}

function linkedEntries(detail: CatalogDetail, values: unknown[]) {
  const links = new Map((detail.links ?? []).map(link => [link.target, link]));
  return Array.from(new Set(values.flatMap(value => {
    const {target} = record(value);
    const link = typeof target === 'string' ? links.get(target) : undefined;
    return link ? [link] : [];
  })));
}

export type DeclaredLevel = {
  level: number;
  entries: CatalogLink[];
  choices: number;
  replacements: number;
  rules: string[];
};

export function declaredProgression(detail: CatalogDetail, unlock?: number) {
  const levels = new Map<number, DeclaredLevel>();
  for (const row of records(detail.data.levels)) {
    if (typeof row.level !== 'number' || row.level < 1 || row.level > 20) continue;
    const grants = records(row.grants);
    const entries = linkedEntries(detail, [
      ...records(row.features), ...records(row.resources), ...grants.map(grant => grant.entry),
    ]);
    const rules = grants.flatMap(grant => grant.kind === 'rule' && typeof grant.description === 'string' ? [grant.description] : []);
    const choices = records(row.choices).length + records(row.featChoices).length;
    const replacements = records(row.replacements).length;
    if (!entries.length && !choices && !replacements && !rules.length) continue;
    const level = Math.max(row.level, unlock ?? 1);
    const existing = levels.get(level);
    if (existing) {
      existing.entries = Array.from(new Set([...existing.entries, ...entries]));
      existing.choices += choices;
      existing.replacements += replacements;
      existing.rules.push(...rules);
    } else {
      levels.set(level, {level, entries, choices, replacements, rules});
    }
  }
  return [...levels.values()].sort((one, other) => one.level - other.level);
}
