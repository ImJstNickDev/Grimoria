import { readEntry, type CatalogDetail } from '../../catalog/api';
import { referenceKey, type EntryRef } from '../api';

type ChoiceEntryRef = EntryRef & {releaseId?: string};

export function createChoiceEntryReader(campaignId: string) {
  const entries = new Map<string, Promise<CatalogDetail>>();
  const lifetime = new AbortController();
  return {
    read(reference: ChoiceEntryRef, includeLinks: boolean) {
      const {entryId, packId, packVersion, revision, releaseId} = reference;
      const key = `${referenceKey(reference)}/${releaseId ?? ''}/${includeLinks}`;
      const existing = entries.get(key);
      if (existing) return existing;
      const request = readEntry(campaignId, {...reference, includeLinks}, undefined, lifetime.signal)
        .then(entry => {
          if (entry.id !== entryId || entry.packId !== packId || entry.version !== packVersion
            || entry.revision !== revision || (releaseId && entry.releaseId !== releaseId)) {
            throw new Error('La revisione selezionata non è disponibile.');
          }
          return entry;
        })
        .catch((error: unknown) => {
          entries.delete(key);
          throw error;
        });
      entries.set(key, request);
      return request;
    },
    dispose() {
      lifetime.abort();
      entries.clear();
    },
  };
}

export type ChoiceEntryReader = ReturnType<typeof createChoiceEntryReader>;
