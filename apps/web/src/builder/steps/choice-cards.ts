import { referenceKey, type CatalogOption, type EntryRef } from '../api';

export type ChoiceCard = {
  id: string;
  name: string;
  source?: string;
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
};

export const sourceLabel = (option: Pick<CatalogOption, 'sourceName' | 'edition'>) =>
  [option.sourceName, option.edition === 'system' ? '' : option.edition].filter(Boolean).join(' · ');

export function catalogCard(option: CatalogOption, available: boolean): ChoiceCard {
  return {
    id: referenceKey(option.reference), name: option.name, source: sourceLabel(option),
    available, historical: option.selectable === false || (!available && option.edition === '2014'),
    reference: option.reference, thumbnailUrl: option.thumbnailUrl,
  };
}
