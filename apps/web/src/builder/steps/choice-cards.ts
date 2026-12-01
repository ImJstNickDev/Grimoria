import { referenceKey, type CatalogOption, type EntryRef } from '../api';

export type ChoiceCard = {
  id: string;
  name: string;
  source?: string;
  book?: ChoiceBook;
  preview?: string;
  available: boolean;
  historical?: boolean;
  problem?: string;
  reference?: EntryRef;
  thumbnailUrl?: string;
};

export type CardGroup = {
  id: string;
  label: string;
  cards: ChoiceCard[];
  selected?: string;
  empty?: string;
  bySource?: boolean | 'multiple';
};

type ChoiceBook = Pick<CatalogOption, 'source' | 'sourceName' | 'edition' | 'family'>;
type BookGroup = {id: string; label?: string; cards: ChoiceCard[]; book?: ChoiceBook};
const alphabetical = new Intl.Collator('it', {sensitivity: 'accent'});
const compareIdentity = (a: string, b: string) => a < b ? -1 : a > b ? 1 : 0;
const activeHandbook = (section: BookGroup) =>
  section.book?.family === 'phb' && section.cards.some(card => !card.historical);

export const sourceLabel = (option: Partial<Pick<ChoiceBook, 'sourceName' | 'edition'>>) =>
  [option.sourceName, option.edition === 'system' ? '' : option.edition].filter(Boolean).join(' · ');

export function choiceBook({source, sourceName, family, edition}: Partial<ChoiceBook>): ChoiceBook | undefined {
  if (source && sourceName && family && edition) return {source, sourceName, family, edition};
}

export function bookGroups(group: CardGroup): BookGroup[] {
  const allCards = [{id: 'cards', cards: group.cards}];
  if (!group.bySource) return allCards;
  const books = new Map<string, BookGroup & {book: ChoiceBook}>();
  const ungrouped: ChoiceCard[] = [];
  for (const card of group.cards) {
    const book = card.book;
    if (!book) {
      ungrouped.push(card);
      continue;
    }
    const id = JSON.stringify([book.source, book.family, book.edition]);
    let section = books.get(id);
    if (!section) {
      section = {id, book, label: sourceLabel(book), cards: []};
      books.set(id, section);
    }
    section.cards.push(card);
  }
  if (books.size === 0 || (group.bySource === 'multiple' && books.size === 1)) return allCards;
  const sections: BookGroup[] = [...books.values()].sort((a, b) =>
    Number(activeHandbook(b)) - Number(activeHandbook(a))
    || alphabetical.compare(a.book.sourceName, b.book.sourceName)
    || compareIdentity(a.id, b.id));
  for (const section of sections) {
    section.cards.sort((a, b) => alphabetical.compare(a.name, b.name)
      || compareIdentity(a.reference?.entryId ?? a.id, b.reference?.entryId ?? b.id)
      || compareIdentity(a.id, b.id));
  }
  if (ungrouped.length) sections.push({id: 'other', label: 'Altre opzioni', cards: ungrouped});
  return sections;
}

export function catalogCard(option: CatalogOption, available: boolean): ChoiceCard {
  return {
    id: referenceKey(option.reference), name: option.name, source: sourceLabel(option), book: choiceBook(option),
    available, historical: option.selectable === false || (!available && option.edition === '2014'),
    reference: option.reference, thumbnailUrl: option.thumbnailUrl,
  };
}
