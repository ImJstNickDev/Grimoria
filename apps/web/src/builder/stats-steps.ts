import type { Ability, AbilityAssignment, BuildInput, DerivedContribution, EntryRef, Evaluation } from './api';

export const pointBuyBudget = 27;
export const pointBuyCosts: Readonly<Record<number, number | undefined>> = {8: 0, 9: 1, 10: 2, 11: 3, 12: 4, 13: 5, 14: 7, 15: 9};
export const standardArray = [15, 14, 13, 12, 10, 8] as const;

export function pointBuySpent(scores: AbilityAssignment['scores']) {
  return Object.values(scores).reduce((total, score) => total + (pointBuyCosts[score] ?? 0), 0);
}

export function canAdjustPointBuy(score: number, step: -1 | 1, remaining: number) {
  const currentCost = pointBuyCosts[score];
  const nextCost = pointBuyCosts[score + step];
  return currentCost != null && nextCost != null && (step < 0 || nextCost - currentCost <= remaining);
}

export function abilityBreakdown(ability: Ability, assignment: AbilityAssignment, evaluation: Evaluation | null) {
  const key = `ability.${ability}`;
  const score = assignment.scores[ability];
  const valid = assignment.method === 'point-buy' ? pointBuyCosts[score] != null
    : assignment.method === 'standard-array' ? standardArray.some(value => value === score)
      : Number.isInteger(score) && score >= 3 && score <= 18;
  const base = valid ? score : null;
  const stat = evaluation?.stats?.values[key];
  if (base != null && stat?.base === base && evaluation?.abilities?.method === assignment.method) {
    return {
      base, total: stat.value, modifier: evaluation.stats?.values[`${key}.modifier`]?.value ?? null,
      increases: stat.contributions.filter(contribution => contribution.applied && contribution.source),
    };
  }

  // Origin bonuses can be shown while the six base scores or the server evaluation are still incomplete.
  const modifiers = (evaluation?.grants ?? []).flatMap(grant => {
    const modifier = grant.benefit.modifier;
    return grant.benefit.kind === 'modifier' && modifier?.stat === key ? [{grant, modifier}] : [];
  });
  const increases: DerivedContribution[] = modifiers.map(({grant, modifier}) => ({
    source: grant.source, level: grant.level, operation: modifier.operation, amount: modifier.value,
    description: '', applied: true,
  }));
  const total = base != null && increases.every(increase => increase.operation === 'add')
    ? base + increases.reduce((sum, increase) => sum + increase.amount, 0) : null;
  const modifier = total != null && Number.isInteger(total) && total >= 1 && total <= 30
    ? Math.floor((total - 10) / 2) : null;
  return {base, total, modifier, increases};
}

type HitPointRow = {
  level: number;
  class: EntryRef;
  classLevel: number | null;
  sides: number | null;
  method: 'maximum' | 'fixed' | 'physical';
  roll: number | undefined;
  base: number | null;
  constitution: number | null;
  minimum: number;
  total: number | null;
};

function sameReference(left: EntryRef | null, right: EntryRef) {
  return left?.entryId === right.entryId && left.packId === right.packId
    && left.packVersion === right.packVersion && left.revision === right.revision;
}

export function hitPointRows(input: BuildInput, evaluation: Evaluation | null): HitPointRow[] {
  const constitution = evaluation?.stats?.values['ability.con.modifier']?.value ?? null;
  return input.classes.map((reference, index) => {
    const level = index + 1;
    const planned = evaluation?.levels[index];
    const step = planned && sameReference(planned.class, reference) ? planned : null;
    const sides = step?.hitDie ?? null;
    const roll = input.hpRolls?.[level];
    const method = level === 1 ? 'maximum' : roll == null ? 'fixed' : 'physical';
    let base = null;
    if (sides != null) {
      if (method === 'maximum') base = sides;
      if (method === 'fixed') base = Math.floor(sides / 2) + 1;
      if (method === 'physical' && roll != null && Number.isInteger(roll) && roll >= 1 && roll <= sides) base = roll;
    }
    const gain = base != null && constitution != null ? base + constitution : null;
    const minimum = level > 1 && gain != null ? Math.max(1 - gain, 0) : 0;
    return {
      class: reference, classLevel: step?.classLevel ?? null, level, sides, constitution, method, roll, base,
      minimum, total: gain == null ? null : gain + minimum,
    };
  });
}

export function verifiedHitPoints(rows: HitPointRow[], evaluation: Evaluation | null) {
  const hp = evaluation?.stats?.values['hp.maximum'];
  if (!hp || !rows.length || rows.length !== evaluation?.levels.length) return null;
  const origins = new Set<DerivedContribution>();
  for (const row of rows) {
    if (row.total == null) return null;
    const origin = hp.contributions.find(contribution => contribution.level === row.level
      && contribution.operation === 'set' && sameReference(contribution.source, row.class));
    const constitution = hp.contributions.find(contribution => contribution.level === row.level && !contribution.source);
    if (!origin || origin.amount !== row.base || constitution?.amount !== row.constitution) return null;
    origins.add(origin);
  }
  const adjustments = hp.contributions.filter(contribution => contribution.applied && contribution.source && !origins.has(contribution));
  const calculated = adjustments.reduce((total, {operation, amount}) => {
    switch (operation) {
      case 'set': return amount;
      case 'add': return total + amount;
      case 'multiply': return total * amount;
      case 'minimum': return Math.max(total, amount);
      case 'maximum': return Math.min(total, amount);
      default: return total;
    }
  }, rows.reduce((total, row) => total + (row.total ?? 0), 0));
  return {value: hp.value, calculated, overrideValue: hp.overrideValue, adjustments};
}
