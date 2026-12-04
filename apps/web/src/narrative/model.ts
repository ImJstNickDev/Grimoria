import type { Playback, Sequence } from './timeline';
import type { Asset } from '../assets/assets';
import type { Graph } from './engine/graph';

export const contentKinds = {
  experience: 'Esperienza interattiva',
  sequence: 'Sequenza multimediale',
  text: 'Testo',
  markdown: 'Documento Markdown',
  image: 'Immagine',
  gallery: 'Galleria',
  document: 'Allegato',
} as const;
export type Kind = keyof typeof contentKinds;
export const noticeModes = {
  silent: 'Silenziosa',
  normal: 'Normale',
  important: 'Importante persistente',
  interactive: 'Interattiva',
  forced_dialog: 'Dialogo forzato',
  cinematic: 'Presentazione cinematografica',
  forced_live: 'Live forzata',
} as const;
export type Mode = keyof typeof noticeModes;
export type NoticePolicy = { mode: Mode; dismissible: boolean; deferrable: boolean; priority: number };
export const defaultNotice = (): NoticePolicy => ({
  mode: 'normal',
  dismissible: true,
  deferrable: false,
  priority: 0,
});
export type Reference =
  | { type: 'compendium'; entryId: string; releaseId: string; revision: number; title?: string }
  | { type: 'publication'; publicationId: string; title?: string };
export type Content = {
  title: string;
  kind: Kind;
  sequence?: Sequence;
  experience?: Graph;
  editorLayout?: import('./engine/studio/canvas-model').StudioLayout;
  markdown: string;
  assets: Asset[];
  references: Reference[];
};
export const blankContent = (): Content => ({
  title: '',
  kind: 'markdown',
  markdown: '',
  assets: [],
  references: [],
});
export type Target = { accountId: string; characterId: string | null };
export type Person = Target & {
  name: string;
  accountName?: string;
  illustrationUrl?: string;
  currentPublicationId?: string | null;
};
export type Receipt = {
  deliveredAt: string | null;
  readAt: string | null;
  revealedAt: string | null;
  sentAt: string;
  pinned: boolean;
};
export type Delivery = Person & { current: boolean; hidden: boolean; revoked: boolean; receipt: Receipt };
export type Publication = {
  playbacks?: Playback[];
  id: string;
  documentId: string;
  revisionId: string;
  sessionId: string | null;
  createdAt: string;
  content: Content;
  notice: NoticePolicy;
  recipients?: Delivery[];
  receipt?: Receipt;
};
export type Program = {
  membershipEpoch: string;
  activeCharacterId: string | null;
  sessionId: string | null;
  programRevision: number;
  current: Publication | null;
  recipients?: Person[];
  programs?: Publication[];
};
export type Revision = {
  id: string;
  createdAt: string;
  content: Content;
  publications?: { id: string; createdAt: string }[];
};
export type DocumentView = {
  id: string;
  revision: string;
  content: Content;
  updatedAt: string;
  revisions?: Revision[];
  nextRevisionCursor?: string | null;
};
export type Page<T> = { items: T[]; nextCursor: string | null };
export type Notice = NoticePolicy & {
  id: string;
  kind: 'roll' | 'publication' | 'chat' | 'experience' | 'inventoryOffer' | 'magicCast' | 'spellReaction' | 'damageReaction';
  targetId: string;
  createdAt: string;
  deferred?: boolean;
  delivered?: boolean;
  opened?: boolean;
};
export type Subtab = 'diretta' | 'inventory' | 'chat' | 'library' | 'interactions';
export function contentPayload(content: Content) {
  if (content.kind === 'experience') {
    return { title: content.title.trim(), kind: content.kind, experience: content.experience, ...(content.editorLayout ? { editorLayout: content.editorLayout } : {}), markdown: '', assetIds: [], references: [] };
  }
  return {
    title: content.title.trim(),
    kind: content.kind,
    ...(content.kind === 'sequence' ? { sequence: content.sequence } : {}),
    markdown: content.kind === 'sequence' ? '' : content.markdown,
    assetIds:
      content.kind === 'sequence'
        ? [...new Set(content.sequence?.segments.flatMap((s) => (s.assetId ? [s.assetId] : [])))]
        : content.assets.map((a) => a.id),
    references: content.references.map(({ title: _, ...ref }) => ref),
  };
}
export function forcedNotice(notices: Notice[]) {
  return notices
    .filter(
      (n) => !n.deferred && (n.mode === 'cinematic' || n.mode === 'forced_dialog' || n.mode === 'forced_live'),
    )
    .sort(
      (a, b) =>
        Number(b.mode === 'cinematic') - Number(a.mode === 'cinematic') ||
        b.priority - a.priority ||
        a.createdAt.localeCompare(b.createdAt) ||
        a.id.localeCompare(b.id),
    )[0];
}
