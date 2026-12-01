import type { EntryRef, StartingPurchase } from '../api';

export { formatCoins, formatCopper, formatPrice } from '../../catalog/money.ts';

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
