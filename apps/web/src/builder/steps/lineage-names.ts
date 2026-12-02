import type { ChoiceOption, EntryRef } from '../api';

// The first private import releases used the materialized variant name as the
// catalog name. These are their source codes in the generated entry IDs.
const importedSources = new Map([
  ['phb-2014', 'phb'],
  ['phb-2024', 'xphb'],
  ['fizban', 'ftd'],
  ['forge-of-the-artificer', 'efa'],
  ['monsters-of-the-multiverse', 'mpmm'],
  ['tasha', 'tce'],
]);

const parenthesizedName = /^([A-Za-z -]+) \((?:([A-Za-z]+); )?([A-Za-z]+)\)$/u;
const separatedName = /^([A-Za-z -]+); ([A-Za-z -]+)$/u;

function importedSlug(name: string) {
  return name.toLowerCase().replace(/[^a-z]+/gu, '-').replace(/^-|-$/gu, '');
}

export function lineageDisplayName({name, entry, label}: ChoiceOption, parent: EntryRef) {
  const [, book] = parent.entryId.split('.');
  if (!entry || entry.packId !== `official.${book}` || parent.packId !== entry.packId
    || parent.packVersion !== entry.packVersion) return name;

  const parenthesized = parenthesizedName.exec(name);
  const separated = separatedName.exec(name);
  const generated = parenthesized ?? separated;
  if (!generated) return name;

  const parentName = parenthesized?.[2] ? `${generated[1]} ${parenthesized[2]}` : generated[1];
  const parentSlug = importedSlug(parentName);
  // A localized name or a differently identified entry keeps its catalog title.
  const prefix = `lineage.${book}.${parentSlug}-`;
  const suffix = `-${importedSlug(name)}`;
  if (parent.entryId !== `species.${book}.${parentSlug}`
    || !entry.entryId.startsWith(prefix) || !entry.entryId.endsWith(suffix)) return name;
  const source = entry.entryId.slice(prefix.length, -suffix.length);
  if (!/^[a-z][a-z0-9]*$/u.test(source)) return name;
  if (label) return label;
  if (source !== importedSources.get(book) || !/^1\.[0-3]\.0$/u.test(entry.packVersion)) return name;

  const optionName = parenthesized ? parenthesized[3] : generated[2];
  return book === 'phb-2024' && separated
    ? optionName.replace(/ (?:Lineage|Ancestry|Legacy)$/u, '')
    : optionName;
}
