import type { Draft, DraftChanges, DraftMode, EntryRef } from './api';
import type { Transcription } from './transcription';

export type DraftBuffer = DraftChanges & {draftId: string; dirty: boolean};
export type BuilderView = {type: 'draft' | 'sheet'; id: string};
export type BuilderSession = {
  view: BuilderView | null;
  buffer: DraftBuffer | null;
  needsReferenceCheck: boolean;
};

export const draftModeLabel: Record<DraftMode, string> = {guided: 'Creazione guidata', transcription: 'Trascrizione'};

export function newBuilderSession(): BuilderSession {
  return {view: null, buffer: null, needsReferenceCheck: false};
}

export function draftBuffer(draft: Draft): DraftBuffer {
  return {
    draftId: draft.id,
    revision: draft.revision,
    name: draft.name,
    build: {...draft.build, classes: draft.build.classes ?? [], choices: draft.build.choices ?? {}},
    targetLevel: draft.targetLevel,
    transcription: draft.transcription,
    policy: draft.policy,
    dirty: false,
  };
}

export function draftOnRefresh(buffer: DraftBuffer | null, draft: Draft) {
  if (buffer?.draftId === draft.id && buffer.dirty) {
    return {buffer, conflicted: buffer.revision !== draft.revision};
  }
  return {buffer: draftBuffer(draft), conflicted: false};
}

export function transcriptionReferences(transcription: Transcription) {
  const refs = transcription.references.slice();
  for (const {reference} of [...transcription.items, ...transcription.effects]) {
    if (reference) refs.push(reference);
  }
  return refs;
}

export function pruneTranscription(transcription: Transcription, isVisible: (ref: EntryRef) => boolean): Transcription {
  return {
    ...transcription,
    references: transcription.references.filter(isVisible),
    items: transcription.items.filter(item => !item.reference || isVisible(item.reference)),
    effects: transcription.effects.filter(effect => !effect.reference || isVisible(effect.reference)),
  };
}
