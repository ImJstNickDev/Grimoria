import type { CatalogDetail } from '../catalog/api';
import type { CombatParticipant } from './model';

type DetailScope = { campaignId: string; participantId: string; catalogRevision: number };
export type CombatCatalogDetail = DetailScope & { detail: CatalogDetail };

export function currentCombatDetail(
  loaded: CombatCatalogDetail | undefined,
  scope: DetailScope,
  reference: CombatParticipant['reference'],
) {
  if (!loaded || !reference || loaded.campaignId !== scope.campaignId
    || loaded.participantId !== scope.participantId || loaded.catalogRevision !== scope.catalogRevision) return;
  const { detail } = loaded;
  if (detail.id === reference.entryId && detail.releaseId === reference.releaseId
    && detail.revision === reference.revision) return detail;
}

// Imported communication qualifiers use a standard stat block note.
export function isCommunicationNote(entry: unknown): entry is { name: string; description: string } {
  return entry !== null && typeof entry === 'object'
    && 'name' in entry && entry.name === 'Languages'
    && 'description' in entry && typeof entry.description === 'string' && entry.description.trim().length > 0
    && !('entry' in entry);
}

export function creatureCommunication(
  detail: CatalogDetail | undefined,
  combatStatBlock?: CombatParticipant['statBlock'],
) {
  const stats = detail?.data.statBlock as Record<string, unknown> | undefined;
  // Only the catalog projection pairs allowed language targets with localized names.
  const spoken = Array.isArray(stats?.languages) ? stats.languages.flatMap((entry: unknown) => {
    if (!entry || typeof entry !== 'object' || !('target' in entry)) return [];
    const link = detail?.links?.find(link => link.target === entry.target);
    return link?.name ? [link.name] : [];
  }) : [];
  // The Combat view already authorizes its own snapshot for the Dungeon Master.
  const noteSource = detail ? stats?.notes : combatStatBlock?.notes;
  const notes = Array.isArray(noteSource)
    ? noteSource.filter(isCommunicationNote).map(entry => entry.description)
    : [];
  return { spoken, notes };
}

export function remainingCombatCatalogFacts(data: CatalogDetail['data']) {
  const { statBlock } = data;
  if (!statBlock || typeof statBlock !== 'object') return data;
  const facts = { ...statBlock } as Record<string, unknown>;
  delete facts.languages;
  if (Array.isArray(facts.notes)) {
    facts.notes = facts.notes.filter(entry => !isCommunicationNote(entry));
  }
  return { ...data, statBlock: facts };
}
