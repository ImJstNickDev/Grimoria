import type { CatalogDetail } from '../../catalog/api';
import { optionLabel } from '../../catalog/homebrew/fields/schema';
import { formatPrice, moneyAmount } from '../../catalog/money';
import type { ChoiceBenefit, ChoiceOption, EntryRef } from '../api';

type WeaponMastery = ChoiceBenefit & {entry: EntryRef; mastery: EntryRef};

export function masteryBenefit(option: ChoiceOption) {
  return option.benefits?.find((benefit): benefit is WeaponMastery =>
    benefit.kind === 'weaponMastery' && Boolean(benefit.entry && benefit.mastery));
}

const categories: Record<string, string> = {simple: 'Arma semplice', martial: 'Arma da guerra'};

function record(value: unknown) {
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
}

export function weaponFacts(entry: CatalogDetail): [string, string][] {
  const {category, damage, alternateDamage, rangeFeet, longRangeFeet, properties, weightLb} = entry.data;
  const labels = new Map(entry.links?.map(link => [link.target, link.name]));
  const label = (value: unknown) => {
    const target = record(value)?.target;
    return typeof target === 'string' ? labels.get(target) ?? '' : '';
  };
  const damageLabel = (lines: unknown) => !Array.isArray(lines) ? '' : lines.flatMap(line => {
    const item = record(line);
    if (!item) return [];
    const dice = record(item.dice);
    let amount = typeof item.fixed === 'number' ? String(item.fixed) : '';
    if (typeof dice?.count === 'number' && typeof dice.sides === 'number') {
      const bonus = typeof dice.bonus === 'number' ? dice.bonus : 0;
      amount = `${dice.count}d${dice.sides}`;
      if (bonus) amount += ` ${bonus < 0 ? '−' : '+'} ${Math.abs(bonus)}`;
    }
    return amount ? [[amount, label(item.type)].filter(Boolean).join(' ')] : [];
  }).join(', ');
  const range = [rangeFeet, longRangeFeet].filter((value): value is number => typeof value === 'number');
  const price = entry.price;
  const facts: [string, string][] = [
    ['Categoria', typeof category === 'string' ? categories[category] ?? optionLabel(category) : ''],
    ['Danni', damageLabel(damage)],
    ['Danni alternativi', damageLabel(alternateDamage)],
    ['Gittata', range.length ? `${range.join('/')} piedi` : ''],
    ['Proprietà', Array.isArray(properties) ? properties.map(label).filter(Boolean).join(', ') : ''],
    ['Peso', typeof weightLb === 'number' ? `${moneyAmount(weightLb)} lb` : ''],
    ['Prezzo', price ? ('currency' in price
      ? formatPrice(price).unit : `${moneyAmount(price.amount)} ${price.symbol ?? price.name}`) : ''],
  ];
  return facts.filter(([, value]) => value !== '');
}
