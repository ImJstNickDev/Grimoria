import type { Ability, BuildInput, OriginAbilityPlan, OriginAbilityToken, OriginAbilityTokens, OriginIncreases } from './api';
import { sameEntry } from './origin-progression.ts';

export const originAbilityTokens = ['A', 'B', 'C'] as const;

export function allocationGroups(plan: OriginAbilityPlan | null | undefined) {
  return new Set(plan?.combinations.flatMap(row => Object.keys(row.choices)) ?? []);
}

function increasesFor(tokens: OriginAbilityTokens) {
  const increases: OriginIncreases = {};
  for (const token of originAbilityTokens) {
    const ability = tokens[token];
    if (ability) increases[ability] = (increases[ability] ?? 0) + 1;
  }
  return increases;
}

function matchesIncreases(left: OriginIncreases, right: OriginIncreases) {
  const keys = Object.keys({...left, ...right}) as Ability[];
  return keys.every(key => (left[key] ?? 0) === (right[key] ?? 0));
}

export function allocationState(build: BuildInput, plan: OriginAbilityPlan) {
  let tokens: OriginAbilityTokens = {};
  if (sameEntry(build.background, plan.source)) {
    const saved = build.originAbilityAllocation;
    const increases: OriginIncreases = saved && sameEntry(saved.source, plan.source)
      ? saved.increases
      : plan.combinations.find(({choices}) => Object.entries(choices).every(([id, [option]]) => {
        return build.choices[id]?.length === 1 && build.choices[id][0] === option;
      }))?.increases ?? {};
    if (build.originAbilityTokens && matchesIncreases(increases, increasesFor(build.originAbilityTokens))) {
      tokens = build.originAbilityTokens;
    } else {
      const positions = plan.eligible.flatMap(ability => Array<Ability>(increases[ability] ?? 0).fill(ability));
      for (const [index, token] of originAbilityTokens.entries()) {
        if (positions[index]) tokens[token] = positions[index];
      }
    }
  }
  const remaining = originAbilityTokens.filter(token => !tokens[token]).length;
  return {tokens, remaining};
}

function proposedAllocation(build: BuildInput, plan: OriginAbilityPlan, key: Ability, token: OriginAbilityToken) {
  if (!sameEntry(build.background, plan.source) || !plan.eligible.includes(key)) return;
  const tokens = {...allocationState(build, plan).tokens};
  const releasing = tokens[token] === key;
  if (releasing) delete tokens[token];
  else tokens[token] = key;
  const increases = increasesFor(tokens);
  const completions = plan.combinations.filter(row => plan.eligible.every(ability => {
    const increment = row.increases[ability] ?? 0;
    return (increases[ability] ?? 0) <= increment
      && (increment === 0 || (build.abilities?.scores[ability] ?? 0) + increment <= 20);
  }));
  if (!releasing && !completions.length) return;
  return {tokens, increases, combination: completions.find(row => matchesIncreases(increases, row.increases))};
}

export function canAllocate(build: BuildInput, plan: OriginAbilityPlan, key: Ability, token: OriginAbilityToken) {
  return proposedAllocation(build, plan, key, token) !== undefined;
}

export function withAllocation(build: BuildInput, plan: OriginAbilityPlan, key: Ability, token: OriginAbilityToken): BuildInput {
  const allocation = proposedAllocation(build, plan, key, token);
  if (!allocation) return build;
  const {tokens, increases, combination} = allocation;
  const choices = {...build.choices};
  for (const id of allocationGroups(plan)) delete choices[id];
  return {
    ...build,
    choices: combination ? {...choices, ...combination.choices} : choices,
    originAbilityAllocation: combination ? undefined : {source: plan.source, increases},
    originAbilityTokens: Object.keys(tokens).length ? tokens : undefined,
  };
}
