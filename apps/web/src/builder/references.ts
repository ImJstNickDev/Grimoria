import type { EntryRef } from './api';

export function referenceKey(ref: EntryRef) {
  return `${ref.packId}/${ref.packVersion}/${ref.entryId}/${ref.revision}`;
}
