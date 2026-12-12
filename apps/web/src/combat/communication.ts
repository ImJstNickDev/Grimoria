import type { CatalogDetail } from '../catalog/api';
import type { EntryRef } from '../builder/api';
import type { CombatParticipant } from './model';

type DetailScope = { campaignId: string; participantId: string; catalogRevision: number };
export type CombatCatalogDetail = DetailScope & { detail: CatalogDetail };

export function currentCombatDetail(
  loaded: CombatCatalogDetail | undefined,
  scope: DetailScope,
  reference: CombatParticipant['reference'] | EntryRef,
) {
  if (!loaded || !reference || loaded.campaignId !== scope.campaignId
    || loaded.participantId !== scope.participantId || loaded.catalogRevision !== scope.catalogRevision) return;
  const { detail } = loaded;
  if (detail.id !== reference.entryId || detail.revision !== reference.revision) return;
  if ('releaseId' in reference
    ? detail.releaseId === reference.releaseId
    : detail.packId === reference.packId && detail.version === reference.packVersion) return detail;
}

export function communicationForm(transformation: CombatParticipant['transformation']) {
  if (transformation && !transformation.suppressed && !transformation.blocksSpeech
    && !transformation.retained?.includes('speech')) return transformation.form;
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
  blocksSpeech = false,
) {
  const stats = detail?.data.statBlock as Record<string, unknown> | undefined;
  const active = combatStatBlock ?? stats;
  // The Combat projection selects the current body's languages. The catalog
  // projection authorizes the targets and supplies their localized names.
  const allowed = new Set(languageTargets(stats));
  const spoken = blocksSpeech ? [] : languageTargets(active).flatMap(target => {
    const name = allowed.has(target) ? detail?.links?.find(link => link.target === target)?.name : undefined;
    return name ? [name] : [];
  });
  const noteSource = active?.notes;
  const notes = Array.isArray(noteSource)
    ? noteSource.filter(isCommunicationNote).map(entry => entry.description)
    : [];
  return { spoken, notes };
}

function languageTargets(stats: CombatParticipant['statBlock']) {
  if (!Array.isArray(stats?.languages)) return [];
  return stats.languages.flatMap((entry: unknown) =>
    entry && typeof entry === 'object' && 'target' in entry && typeof entry.target === 'string'
      ? [entry.target] : [],
  );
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
