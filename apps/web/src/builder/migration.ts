import type { CatalogLock } from '../catalog/api';
import type { EntryRef } from './api';

export type MigrationPair = {packId: string; fromVersion: string; toVersion: string};
export type MigrationChange = {
  from: EntryRef;
  to: EntryRef | null;
  status: 'changed' | 'unchanged' | 'replaced' | 'retired';
  name: string;
  targetName: string | null;
  reason: string | null;
  dependencies?: {from: EntryRef | null; to: EntryRef | null; fromName: string | null; toName: string | null}[];
};
export type MigrationPreview = {
  sheetRevision: number;
  lockRevision: string;
  changes: MigrationChange[];
};

export function migrationTargets(refs: readonly EntryRef[], lock: CatalogLock) {
  const versions = new Map<string, Set<string>>();
  for (const {packId, packVersion} of refs) {
    if (!versions.has(packId)) versions.set(packId, new Set());
    versions.get(packId)?.add(packVersion);
  }
  const active = new Set(lock.releaseIds);
  return lock.available.filter(release => active.has(release.id)).flatMap(release =>
    Array.from(versions.get(release.packId) ?? [])
      .filter(fromVersion => fromVersion !== release.version)
      .map(fromVersion => ({packId: release.packId, fromVersion, toVersion: release.version, name: release.name})));
}

export function selectedMigrationRefs(
  changes: readonly Pick<MigrationChange, 'from' | 'to' | 'reason'>[],
  indices: readonly number[],
) {
  return Array.from(new Set(indices)).flatMap(index => {
    const change = changes[index];
    return change?.to && !change.reason ? [change.from] : [];
  });
}
