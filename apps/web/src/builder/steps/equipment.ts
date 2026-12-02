import type { ChoiceView, EntryRef, StartingPurchase } from '../api';

export { formatCoins, formatCopper, formatPrice } from '../../catalog/money.ts';

export function equipmentSelectionStatus(optionId: string, retained: readonly string[], pending?: boolean) {
  if (retained.includes(optionId)) return 'active';
  return pending ? 'selected' : 'review';
}

export function equipmentChoiceComplete(choice: Pick<ChoiceView, 'min' | 'max' | 'options'>, selected: readonly string[], retained: readonly string[]) {
  return selected.length >= choice.min && selected.length <= choice.max &&
    selected.length === retained.length && selected.every(id =>
      retained.includes(id) && choice.options.some(option => option.id === id && option.available));
}

export function equipmentChoiceSummaryStatus(choice: Pick<ChoiceView, 'min' | 'max' | 'options' | 'equipmentNote'>,
  selected: readonly string[], retained: readonly string[], pending = false) {
  if (choice.equipmentNote && !choice.options.length && !selected.length) return 'complete';
  if (equipmentChoiceComplete(choice, selected, retained)) return 'complete';
  if (selected.length > choice.max || selected.some(id => !choice.options.some(option => option.id === id && option.available))) return 'review';
  if (!pending && selected.some(id => !retained.includes(id))) return 'review';
  if (selected.length < choice.min) return 'incomplete';
  return pending ? 'pending' : 'review';
}

export function nextPurchaseQuantity(quantity: number, step = 1) {
  return (Math.floor(quantity / step) + 1) * step;
}

export function changePurchaseQuantity(purchases: StartingPurchase[], entry: EntryRef, quantity: number) {
  const index = purchases.findIndex(({entry: current}) =>
    current.entryId === entry.entryId && current.revision === entry.revision &&
    current.packId === entry.packId && current.packVersion === entry.packVersion);
  if (quantity === 0) return purchases.filter((_, position) => position !== index);
  if (index === -1) return [...purchases, {entry, quantity}];
  return purchases.map((purchase, position) => position === index ? {...purchase, quantity} : purchase);
}
