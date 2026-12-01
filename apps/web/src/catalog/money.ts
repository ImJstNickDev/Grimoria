import type { Coin, ShopPrice } from '../builder/api';

const coinLabels = {pp: 'mp', gp: 'mo', ep: 'me', sp: 'ma', cp: 'mr'} satisfies Record<Coin, string>;
const copperRates = {pp: 1000, gp: 100, ep: 50, sp: 10, cp: 1} satisfies Record<Coin, number>;
const coinAmount = new Intl.NumberFormat('it-IT', {useGrouping: true, maximumFractionDigits: 20});

export function moneyAmount(amount: number | string | bigint) {
  if (typeof amount !== 'string') return coinAmount.format(amount);
  const decimal = /^(\d+)(?:\.(\d+))?$/.exec(amount);
  if (decimal) {
    const [, whole, fraction] = decimal;
    return `${coinAmount.format(BigInt(whole))}${fraction ? `,${fraction}` : ''}`;
  }
  // Some stored quotes use exponent notation. Intl accepts a decimal string
  // without first rounding it to a Number.
  const format = coinAmount.format as (value: number | bigint | string) => string;
  return format(amount);
}

export function formatCoins(coins: Partial<Record<Coin, number>>) {
  return (Object.keys(coinLabels) as Coin[])
    .flatMap(coin => coins[coin] ? [`${moneyAmount(coins[coin])} ${coinLabels[coin]}`] : []).join(', ');
}

export function coinTotal(coins: Partial<Record<Coin, number>>) {
  return (Object.keys(copperRates) as Coin[])
    .reduce((sum, coin) => sum + (coins[coin] ?? 0) * copperRates[coin], 0);
}

function copperFraction(numerator: number, denominator = 1) {
  const value = BigInt(numerator);
  const divisor = BigInt(denominator);
  const absolute = value < 0n ? -value : value;
  const whole = absolute / divisor;
  const gp = whole / 100n;
  const sp = whole % 100n / 10n;
  const cp = whole % 10n;
  let remainder = absolute % divisor;
  let fraction = '';
  while (remainder) {
    remainder *= 10n;
    fraction += (remainder / divisor).toString();
    remainder %= divisor;
  }
  const coins = [
    gp ? `${moneyAmount(gp)} mo` : '',
    sp ? `${moneyAmount(sp)} ma` : '',
    cp || fraction ? `${cp}${fraction ? `,${fraction}` : ''} mr` : '',
  ].filter(Boolean);
  return `${value < 0n ? '−' : ''}${coins.join(', ') || '0 mr'}`;
}

export function formatCopper(copper: number) {
  return copperFraction(copper);
}

export function formatPrice(price: ShopPrice) {
  const original = `${moneyAmount(price.originalAmount ?? price.amount)} ${coinLabels[price.currency]}`;
  if (price.lotCopper == null) return {unit: original, original, lot: undefined};
  // This is the reduced exact quote. The server bounds the lot and its
  // denominator divides a power of ten because the source cost is decimal.
  const quantity = price.quantityStep ?? 1;
  return {
    unit: copperFraction(price.lotCopper, quantity),
    original,
    lot: quantity > 1 ? `${moneyAmount(quantity)} per ${formatCopper(price.lotCopper)}` : undefined,
  };
}
