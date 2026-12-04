import { referenceKey, type EntryRef, type Sheet, type SheetReference } from '../../builder/api';
import { resourceLabel } from '../../builder/labels';
import type { TranscribedItem } from '../../builder/transcription';
import type { IconName } from '../../ui/Icon.svelte';
import type { RuntimeFavorite, RuntimeResource, RuntimeRest, RuntimeView } from '../runtime-api';

export type RuntimePage = 'resources' | 'magic' | 'inventory' | 'profile';
export const restNames: Record<RuntimeRest, string> = { short: 'Riposo breve', long: 'Riposo lungo' };

const levelNumbers = ['', 'I', 'II', 'III', 'IV', 'V', 'VI', 'VII', 'VIII', 'IX'];
export const levelLabel = (level: number) => levelNumbers[level] || String(level);
export const isSlot = (resource: RuntimeResource) => resource.kind === 'spellSlot' || resource.kind === 'pactSlot';
export const hitDie = (resource: RuntimeResource) => /^hit-dice\.(d[1-9][0-9]*)$/.exec(resource.key ?? '')?.[1];
export function resourceName(resource: RuntimeResource) {
  if (resource.slotLevel && isSlot(resource)) {
    const level = levelLabel(resource.slotLevel);
    return resource.kind === 'pactSlot' ? `Magia del Patto · ${level}` : `Livello ${level}`;
  }
  return resource.name && resource.name !== resource.key
    ? resource.name : resourceLabel({key: resource.key ?? resource.name, spellLevel: resource.slotLevel});
}
export function recoverable(resource: RuntimeResource, rest: RuntimeRest) {
  const recovery = resource.recoveries?.find(item => item.rest === rest);
  if (!recovery) return null;
  const missing = resource.recoverable ?? resource.maximum - resource.current;
  return recovery.kind === 'full' ? missing : Math.min(missing, recovery.amount ?? 0);
}

export type PageEntry = {
  id: string;
  name: string;
  source?: string;
  summary?: string;
  icon: IconName;
  pin?: SheetReference;
  item?: TranscribedItem;
  favorite?: RuntimeFavorite;
};
export type ResourceGroup = { label: string; entries: PageEntry[] };
export type ResourceCard = { resource: RuntimeResource; entry: PageEntry };

export function referenceIndex(sheet: Sheet) {
  return new Map(sheet.references.map(pin => [referenceKey(pin), pin]));
}

export function sourceName(reference: EntryRef | null | undefined, pins: Map<string, SheetReference>) {
  return reference ? pins.get(referenceKey(reference))?.name : undefined;
}

function favoriteIndex(favorites: RuntimeFavorite[]) {
  return new Map(favorites.flatMap(favorite => favorite.reference ? [[referenceKey(favorite.reference), favorite] as const] : []));
}

export function iconFor(kind?: string): IconName {
  switch (kind) {
    case 'spell': return 'spell-slot';
    case 'trait': return 'darkvision';
    case 'feat': return 'feat';
    case 'weapon': return 'mastery';
    case 'armor': case 'shield': return 'armor';
    case 'currency': return 'currency';
    case 'item': case 'equipment': case 'magic-item': return 'equipment';
    default: return 'book-open';
  }
}

export function pageEntry(pin: SheetReference, favorites = new Map<string, RuntimeFavorite>(), source = pin.sourceName): PageEntry {
  const id = referenceKey(pin);
  return {id, pin, name: pin.name ?? 'Voce del Compendium', source, icon: iconFor(pin.kind), favorite: favorites.get(id)};
}

export function resourcesFor(sheet: Sheet, resources: RuntimeResource[], favorites: RuntimeFavorite[]) {
  const pins = referenceIndex(sheet);
  const favoriteEntries = favoriteIndex(favorites);
  const tracked = resources.filter(resource => !isSlot(resource) && !hitDie(resource)).map(resource => {
    const pin = resource.reference ? pins.get(referenceKey(resource.reference)) : undefined;
    const source = resource.sources?.map(ref => sourceName(ref, pins)).filter(Boolean).join(' · ');
    const entry: PageEntry = pin
      ? pageEntry(pin, favoriteEntries, source || pin.sourceName)
      : {id: resource.id, name: resourceName(resource), icon: 'feat', source};
    return {entry, resource};
  });
  const trackedPins = new Set(tracked.flatMap(({entry}) => entry.pin ? [referenceKey(entry.pin)] : []));
  const groups = new Map([
    ['features', {label: 'Privilegi di classe', entries: [] as PageEntry[]}],
    ['traits', {label: 'Tratti di specie', entries: [] as PageEntry[]}],
    ['feats', {label: 'Talenti', entries: [] as PageEntry[]}],
    ['other', {label: 'Altre capacità', entries: [] as PageEntry[]}],
  ]);
  const sources = new Map<string, EntryRef>();
  for (const grant of sheet.evaluation?.grants ?? []) {
    if (grant.benefit.kind === 'entry' && grant.benefit.entry) {
      sources.set(referenceKey(grant.benefit.entry), grant.source);
    }
  }
  for (const pin of sheet.references) {
    const key = referenceKey(pin);
    if (trackedPins.has(key)) continue;
    const group = pin.kind === 'trait' ? 'traits' : pin.kind === 'feat' ? 'feats' : pin.kind === 'feature' ? 'features'
      : ['action', 'option', 'rule'].includes(pin.kind ?? '') ? 'other' : null;
    if (group) groups.get(group)?.entries.push(pageEntry(pin, favoriteEntries, sourceName(sources.get(key), pins) || pin.sourceName));
  }
  return {tracked, groups: [...groups.values()].filter(group => group.entries.length)};
}

export type SpellEntry = PageEntry & {level?: number; pact: boolean; ordinary: boolean; canUseSlot: boolean};
export function spellsFor(sheet: Sheet, favorites: RuntimeFavorite[], preparations: RuntimeView['preparedSpells'] = []): SpellEntry[] {
  const pins = referenceIndex(sheet);
  const favoriteEntries = favoriteIndex(favorites);
  const grantSources = new Map<string, Set<SheetReference>>();
  const alwaysPrepared = new Set<string>();
  const prepared = new Set<string>();
  const changedClasses = new Set(preparations.map(row => referenceKey(row.class)));
  function add(spell: EntryRef, source: EntryRef) {
    const pinned = pins.get(referenceKey(source));
    if (!pinned) return;
    const key = referenceKey(spell);
    const sources = grantSources.get(key) ?? new Set();
    sources.add(pinned);
    grantSources.set(key, sources);
  }
  for (const grant of sheet.evaluation?.grants ?? []) {
    if (grant.benefit.kind === 'entry' && grant.benefit.entry) {
      add(grant.benefit.entry, grant.source);
      for (const other of grant.alsoGrantedBy ?? []) add(grant.benefit.entry, other.source);
    }
  }
  for (const spell of sheet.evaluation?.grantedSpells ?? []) add(spell.entry, spell.source);
  for (const spell of sheet.evaluation?.alwaysPreparedSpells ?? []) {
    alwaysPrepared.add(referenceKey(spell.entry));
    add(spell.entry, spell.class);
  }
  for (const row of preparations) {
    for (const spell of row.prepared) {
      prepared.add(referenceKey(spell));
      add(spell, row.class);
    }
  }
  function castingSources(sources: SheetReference[]) {
    const found = new Set<SheetReference>();
    const visited = new Set<SheetReference>();
    const queue = [...sources];
    for (const source of queue) {
      if (visited.has(source)) continue;
      visited.add(source);
      if (source.castingAbility || source.castingPact) found.add(source);
      else queue.push(...grantSources.get(referenceKey(source)) ?? []);
    }
    return [...found];
  }
  return sheet.references.filter(pin => pin.kind === 'spell').map(pin => {
    const key = referenceKey(pin);
    const sources = [...grantSources.get(key) ?? []];
    const casting = castingSources(sources);
    const pact = casting.some(source => source.castingPact);
    const ordinary = !pact || casting.some(source => !source.castingPact);
    const entry = pageEntry(pin, favoriteEntries, sources.map(source => source.name).filter(Boolean).join(' · ') || pin.sourceName);
    const canUseSlot = pin.spellLevel === 0 || alwaysPrepared.has(key) || prepared.has(key)
      || (!sources.length && (sheet.mode !== 'guided' || !changedClasses.size))
      || sources.some(source => !changedClasses.has(referenceKey(source)));
    const summary = alwaysPrepared.has(key) ? 'Sempre preparato' : prepared.has(key) ? 'Preparato'
      : !canUseSlot ? 'Non preparato' : undefined;
    return {...entry, level: pin.spellLevel, pact, ordinary, summary, canUseSlot};
  }).sort((a, b) => a.name.localeCompare(b.name, 'it'));
}

export function equipmentFor(sheet: Sheet, favorites: RuntimeFavorite[]) {
  const pins = referenceIndex(sheet);
  const favoriteEntries = favoriteIndex(favorites);
  return (sheet.state.items ?? []).map(item => {
    const pin = item.reference ? pins.get(referenceKey(item.reference)) : undefined;
    const pinned = pin ? pageEntry(pin, favoriteEntries) : undefined;
    const entry: PageEntry = {
      ...pinned, id: item.id, name: item.name.trim() || pinned?.name || 'Oggetto',
      summary: item.description || undefined, icon: pinned?.icon ?? 'equipment', item,
    };
    return entry;
  });
}
