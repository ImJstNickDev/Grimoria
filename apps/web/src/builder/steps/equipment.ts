import type { Coin, EntryRef, StartingPurchase } from '../api';

const coinLabels = {pp: 'mp', gp: 'mo', ep: 'me', sp: 'ma', cp: 'mr'} satisfies Record<Coin, string>;
const coinAmount = new Intl.NumberFormat('it', {useGrouping: false, maximumFractionDigits: 20});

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

export function formatCoins(coins: Partial<Record<Coin, number>>) {
  return (Object.keys(coinLabels) as Coin[])
    .flatMap(coin => coins[coin] ? [`${coinAmount.format(coins[coin])} ${coinLabels[coin]}`] : []).join(', ');
}

export function formatCopper(copper: number) {
  const absolute = Math.abs(copper);
  const coins = formatCoins({gp: Math.floor(absolute / 100), sp: Math.floor(absolute % 100 / 10), cp: absolute % 10});
  return `${copper < 0 ? '−' : ''}${coins || '0 mr'}`;
}
