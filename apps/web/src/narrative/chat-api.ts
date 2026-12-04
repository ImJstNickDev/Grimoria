import type { Asset } from '../assets/assets';
import type { Reference } from './model';

export type Thread = {
  id: string;
  recipientJoinedAt: string;
  name: string;
  characterId: string | null;
  characterName: string | null;
  unread: number;
};
export type ChatLine = {
  id: string;
  authorId: string;
  authorName: string;
  authorRole: 'dm' | 'player';
  body: string;
  createdAt: string;
  editedAt: string | null;
  characterId: string | null;
  pinned: boolean;
  revision: number;
  quote: { id: string; authorName: string; body: string } | null;
  references: Reference[];
  assets: Asset[];
};
export type ChatPage = {
  items: ChatLine[];
  nextCursor: string | null;
  sessions: { id: string; startedAt: string }[];
};

export function day(time: string) {
  return new Intl.DateTimeFormat('it', { day: 'numeric', month: 'long', year: 'numeric' }).format(new Date(time));
}
export function hour(time: string) {
  return new Intl.DateTimeFormat('it', { hour: '2-digit', minute: '2-digit' }).format(new Date(time));
}
