import type { AvailableRelease, Source } from '../api';

export type Language = 'it' | 'en';
export type Scope = 'campaign' | 'instance';

export interface Translation {
  name: string;
  description: string;
  aliases?: string[];
}

export interface CatalogReference {
  id: string;
  kind: string;
  name: string;
}

export interface Illustration {
  path: string;
  alt: Partial<Record<string, string>>;
}

export interface Entry {
  id: string;
  kind: string;
  source: string;
  revision: number;
  visibility: 'public' | 'dm';
  translations: Partial<Record<string, Translation>>;
  data: Record<string, unknown>;
  relations: {kind: string; target: string}[];
  thumbnail?: string;
  illustrations?: Illustration[];
}

export interface Draft {
  id: string;
  version: number;
  entry: Entry;
  provenance: null | {
    entryId: string;
    revision: number;
    source: string;
    draftId?: string;
    releaseId?: string;
    catalogOrigin?: {entryId: string; releaseId: string};
  };
  publishedReleaseId: string | null;
}

export interface DuplicateOrigin {
  entryId: string;
  releaseId: string;
  name: string;
  kind: string;
}

export type { Source } from '../api';

export interface Dependency {
  id: string;
  version: string;
}

export type Release = AvailableRelease;

interface Manual {
  id: string;
  name: string;
  version: string;
  scope: Scope;
  sources: Source[];
  dependencies: Dependency[];
}

export interface Review {
  valid: boolean;
  diagnostics: {path: string; message: string}[];
  entries: Entry[];
}

export const sourcePattern = '[a-z][a-z0-9]*(?:-[a-z0-9]+)*';
export const identifierPattern = `${sourcePattern}[.]${sourcePattern}[.]${sourcePattern}`;

export function slug(value: string) {
  const normalized = value.normalize('NFKD').toLowerCase().replace(/\p{M}/gu, '')
    .replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
  return /^\d/.test(normalized) ? `voce-${normalized}` : normalized;
}

export function entryIdentifier(kind: string, source: string, name: string) {
  const nameSlug = slug(name);
  return kind && source && nameSlug ? `${kind}.${source}.${nameSlug}` : '';
}

export function entryName(entry: Entry, preferred: Language = 'it') {
  return entry.translations?.[preferred]?.name || entry.translations?.[preferred === 'it' ? 'en' : 'it']?.name || entry.id || 'Senza titolo';
}

export function originReleaseIds(drafts: Draft[]) {
  const releases = new Set<string>();
  for (const {provenance} of drafts) {
    const id = provenance?.catalogOrigin?.releaseId ?? provenance?.releaseId;
    if (id) releases.add(id);
  }
  return releases;
}

export function publicationRequest(drafts: Draft[], manual: Manual) {
  const languages = new Set(drafts.flatMap(({entry}) => [
    ...Object.keys(entry.translations ?? {}),
    ...(entry.illustrations ?? []).flatMap(({alt}) => Object.keys(alt ?? {})),
  ]));
  return {
    drafts: drafts.map(({id, version}) => ({id, version})),
    scope: manual.scope,
    manifest: {
      schemaVersion: 1,
      id: manual.id,
      name: manual.name,
      version: manual.version,
      sources: manual.sources,
      languages: [...languages].sort(),
      dependencies: manual.dependencies,
    },
  };
}
