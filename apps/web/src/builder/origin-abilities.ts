import type { Ability, BuildInput, OriginAbilityPlan, OriginIncreases } from './api';
import { sameEntry } from './origin-progression.ts';

const originBudget = 3;
export const allocationValues = [0, 1, 2] as const;
export type AllocationValue = typeof allocationValues[number];

export function allocationGroups(plan: OriginAbilityPlan | null | undefined) {
  return new Set(plan?.combinations.flatMap(row => Object.keys(row.choices)) ?? []);
}

export function allocationState(build: BuildInput, plan: OriginAbilityPlan) {
  let increases: OriginIncreases = {};
  if (sameEntry(build.background, plan.source)) {
    const saved = build.originAbilityAllocation;
    if (saved && sameEntry(saved.source, plan.source)) {
      increases = saved.increases;
    } else {
      increases = plan.combinations.find(({choices}) => Object.entries(choices).every(([id, [option]]) => {
        return build.choices[id]?.length === 1 && build.choices[id][0] === option;
      }))?.increases ?? {};
    }
  }
  return {increases, remaining: originBudget - Object.values(increases).reduce((total, amount) => total + amount, 0)};
}

function proposedAllocation(build: BuildInput, plan: OriginAbilityPlan, key: Ability, amount: AllocationValue) {
  const increases = {...allocationState(build, plan).increases};
  if (amount === 0) delete increases[key];
  else increases[key] = amount;
  return increases;
}

function fitsBase(build: BuildInput, plan: OriginAbilityPlan, increases: OriginIncreases) {
  return plan.eligible.every(key => !increases[key] || (build.abilities?.scores[key] ?? 0) + increases[key] <= 20);
}

export function canAllocate(build: BuildInput, plan: OriginAbilityPlan, key: Ability, amount: AllocationValue) {
  if (!sameEntry(build.background, plan.source) || !plan.eligible.includes(key)) return false;
  const increases = proposedAllocation(build, plan, key, amount);
  return amount === 0 || plan.combinations.some(row => fitsBase(build, plan, row.increases)
    && plan.eligible.every(ability => (increases[ability] ?? 0) <= (row.increases[ability] ?? 0)));
}

export function withAllocation(build: BuildInput, plan: OriginAbilityPlan, key: Ability, amount: AllocationValue): BuildInput {
  if (!canAllocate(build, plan, key, amount)) return build;
  const increases = proposedAllocation(build, plan, key, amount);
  const combination = plan.combinations.find(row => fitsBase(build, plan, row.increases)
    && plan.eligible.every(ability => (increases[ability] ?? 0) === (row.increases[ability] ?? 0)));
  const choices = {...build.choices};
  for (const id of allocationGroups(plan)) delete choices[id];
  if (combination) return {...build, choices: {...choices, ...combination.choices}, originAbilityAllocation: undefined};
  return {...build, choices, originAbilityAllocation: {source: plan.source, increases}};
}
