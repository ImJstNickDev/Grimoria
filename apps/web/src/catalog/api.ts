import type { ShopPrice } from '../builder/api';
import { campaignPath } from '../campaigns/api';
import { api, ApiError, errorMessage, sessionInvalidEvent } from '../ui/api';

export type Language = 'it' | 'en';
export type Source = { id: string; name: string; edition: '2014' | '2024' | 'system'; family: string };
export type AvailableRelease = {
  id: string; packId: string; version: string; name: string; sources: Source[]; dependencies: string[];
};
export type CatalogLock = { ruleset: '2024'; releaseIds: string[]; available: AvailableRelease[] };
export type LockDiff = {
  baseReleaseIds: string[];
  added: string[];
  changed: string[];
  removed: string[];
  affected: {
    consumer: string; entryId: string; releaseId: string; revision: number;
    characterId?: string; characterName?: string;
  }[];
};

export type CatalogItem = {
  id: string; name: string; kind: string; language: string;
  source: string; sourceName: string; edition: string; family: string;
  packId: string; version: string; releaseId: string; revision: number;
};
export type EntryIllustrationView = { alt: string; language: string; url: string };

export type CatalogLink = {
  target: string; releaseId: string; revision: number; name: string; packId: string; packVersion: string;
};
export type CatalogPrice = ShopPrice | {amount: string; symbol?: string; name: string};
export type CatalogDetail = CatalogItem & {
  description: string;
  price?: CatalogPrice;
  illustrations?: EntryIllustrationView[];
  data: Record<string, unknown>;
  relations: { kind: string; target: string; releaseId: string; revision: number; name?: string; language?: string }[];
  links?: CatalogLink[];
  visibility: string;
};
export type SearchResult = {
  items: CatalogItem[];
  total: number;
  facets: { sources: Pick<Source, 'id' | 'name'>[]; kinds: string[] };
};
export type SearchFilters = { q: string; kind: string; source: string; offset: number };

export type InstalledRelease = {
  releaseId: string; packId: string; version: string; name: string;
  entryCount: number; campaignCount: number; referenceCount: number;
  status: 'installed' | 'referenced'; installedAt: string;
};
export type Diagnostic = { file: string; path: string; code: string; message: string };
export type Validation = {
  valid: boolean;
  status: 'candidate' | 'installed' | 'invalid';
  packId?: string;
  version?: string;
  name?: string;
  entryCount?: number;
  errors: Diagnostic[];
};
type InstallResult = { releaseId: string; packId: string; version: string; status: 'installed' };

const campaignCatalogPath = (campaignId: string) => `${campaignPath(campaignId)}/catalog`;
const adminCatalogPath = '/admin/catalog';
export const pageSize = 25;

export const readLock = (id: string, signal?: AbortSignal) =>
  api<CatalogLock>(`${campaignCatalogPath(id)}/lock`, { signal });

export function previewLock(id: string, releaseIds: string[], signal: AbortSignal) {
  const params = new URLSearchParams({ releaseIds: releaseIds.join(',') });
  return api<LockDiff>(`${campaignCatalogPath(id)}/diff?${params}`, { signal });
}

export function saveLock(id: string, releaseIds: string[], expectedReleaseIds: string[], signal: AbortSignal) {
  return api<CatalogLock>(`${campaignCatalogPath(id)}/lock`, {
    method: 'PUT',
    body: { ruleset: '2024', releaseIds, expectedReleaseIds },
    signal,
  });
}

export const readLanguage = (id: string, signal: AbortSignal) =>
  api<{ language: Language }>(`${campaignCatalogPath(id)}/language`, { signal });

export const saveLanguage = (id: string, language: Language, signal: AbortSignal) =>
  api<{ language: Language }>(`${campaignCatalogPath(id)}/language`, {
    method: 'PUT', body: { language }, signal,
  });

export function searchCatalog(id: string, filters: SearchFilters, language: Language, signal: AbortSignal) {
  const params = new URLSearchParams({ lang: language, offset: String(filters.offset), limit: String(pageSize) });
  const query = filters.q.trim();
  if (query) params.set('q', query);
  if (filters.kind) params.set('kind', filters.kind);
  if (filters.source) params.set('source', filters.source);
  return api<SearchResult>(`${campaignCatalogPath(id)}/search?${params}`, { signal });
}

export type EntryTarget = {
  entryId: string; releaseId?: string; revision?: number; packId?: string; packVersion?: string; includeLinks?: boolean;
};

export function readEntry(id: string, target: EntryTarget, language: Language | undefined, signal: AbortSignal) {
  const params = new URLSearchParams();
  if (language) params.set('lang', language);
  if (target.releaseId) params.set('releaseId', target.releaseId);
  if (target.packId) params.set('packId', target.packId);
  if (target.packVersion) params.set('packVersion', target.packVersion);
  if (target.includeLinks) params.set('includeLinks', 'true');
  if (target.revision !== undefined) params.set('revision', String(target.revision));
  return api<CatalogDetail>(`${campaignCatalogPath(id)}/entries/${encodeURIComponent(target.entryId)}?${params}`, { signal });
}

export function authorizedIllustrationUrl(campaignId: string, entry: CatalogItem, index: number, url: string) {
  const params = new URLSearchParams({ releaseId: entry.releaseId, revision: String(entry.revision) });
  const expected = `/api/v1${campaignCatalogPath(campaignId)}/entries/${encodeURIComponent(entry.id)}/illustrations/${index}?${params}`;
  return url === expected ? expected : undefined;
}

export const listInstalledReleases = (signal: AbortSignal) =>
  api<{ releases: InstalledRelease[] }>(`${adminCatalogPath}/releases`, { signal });

export function readPack(file: File): Promise<string> {
  if (!file.name.toLowerCase().endsWith('.zip')) return file.text();
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.addEventListener('load', () => {
      const encoded = String(reader.result);
      resolve(JSON.stringify({ archiveBase64: encoded.slice(encoded.indexOf(',') + 1) }));
    });
    reader.addEventListener('error', () => reject(reader.error));
    reader.readAsDataURL(file);
  });
}

// The normal JSON client maps errors to ApiError. Keep the report body for pack diagnostics
// and send raw JSON so the backend can report malformed input with file and field.
export async function submitPack(operation: 'validate' | 'install', body: string, signal: AbortSignal) {
  const response = await fetch(`/api/v1${adminCatalogPath}/${operation}`, {
    method: 'POST',
    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
    cache: 'no-store',
    credentials: 'same-origin',
    redirect: 'error',
    body,
    signal,
  });
  const payload = await response.json().catch(() => undefined);
  if (response.ok && operation === 'install' && typeof payload?.releaseId === 'string') {
    const { releaseId, packId, version } = payload as InstallResult;
    return { releaseId, packId, version, status: 'installed' } satisfies InstallResult;
  }
  if (Array.isArray(payload?.errors) && (response.ok || response.status === 422 || response.status === 409)) {
    return payload as Validation;
  }
  if (response.status === 401) window.dispatchEvent(new Event(sessionInvalidEvent));
  throw new ApiError(response.status, payload?.error?.code ?? 'http_error', payload?.error?.message);
}

export function catalogError(error: unknown, fallback: string) {
  if (error instanceof ApiError) {
    if (error.status === 413) return 'Il pacchetto supera la dimensione massima accettata.';
    if ([400, 409, 422].includes(error.status) && error.detail) return error.detail;
  }
  return errorMessage(error, fallback);
}

export const languageNames: Record<string, string> = { it: 'Italiano', en: 'Inglese' };

const relationNames: Record<string, string> = {
  addToSpellList: 'Aggiunge alla lista degli incantesimi',
  revisionOf: 'Revisione di',
  variantOf: 'Variante di',
  grants: 'Conferisce',
  prerequisite: 'Prerequisito',
  references: 'Riferimento',
};
export const relationName = (kind: string) => relationNames[kind] ?? kind;
