import assert from 'node:assert/strict';
import test from 'node:test';
import { allocationState, canAllocate, withAllocation } from '../src/builder/origin-abilities.ts';
import { withOrigin } from '../src/builder/origin-progression.ts';

const source = {packId: 'ledger', packVersion: '1.0.0', entryId: 'background.ledger.scribe', revision: 1};
const plan = {
  source, eligible: ['str', 'dex', 'wis'], combinations: [
    {increases: {str: 2, dex: 1}, choices: {root: ['split'], child: ['str-dex']}},
    {increases: {str: 2, wis: 1}, choices: {root: ['split'], child: ['str-wis']}},
    {increases: {str: 1, dex: 1, wis: 1}, choices: {root: ['spread'], otherChild: ['all']}},
  ],
};
const start = {background: source, classes: [], abilities: {method: 'physical-rolls', scores: {str: 18}}, choices: {training: ['retained']}};

test('new allocations start with three unassigned tokens', () => {
  assert.deepEqual(allocationState(start, plan), {tokens: {}, remaining: 3});
});

test('partial and complete drafts restore the same tokens, including a noncanonical order', () => {
  const partial = withAllocation(start, plan, 'str', 'C');
  assert.deepEqual(partial.choices, start.choices);
  assert.deepEqual(partial.originAbilityAllocation, {source, increases: {str: 1}});
  assert.deepEqual(allocationState(JSON.parse(JSON.stringify(partial)), plan), {tokens: {C: 'str'}, remaining: 2});
  const finished = withAllocation(withAllocation(partial, plan, 'str', 'B'), plan, 'dex', 'A');
  assert.deepEqual(finished.choices, {training: ['retained'], root: ['split'], child: ['str-dex']});
  assert.deepEqual(allocationState(JSON.parse(JSON.stringify(finished)), plan), {tokens: {A: 'dex', B: 'str', C: 'str'}, remaining: 0});
  assert.deepEqual(finished.abilities, start.abilities);
});

test('a token moves as one operation and releases when pressed on its current ability', () => {
  const partial = withAllocation(start, plan, 'dex', 'B');
  const moved = withAllocation(partial, plan, 'wis', 'B');
  assert.deepEqual(allocationState(moved, plan), {tokens: {B: 'wis'}, remaining: 2});
  assert.deepEqual(moved.originAbilityAllocation, {source, increases: {wis: 1}});
  const cleared = withAllocation(moved, plan, 'wis', 'B');
  assert.deepEqual(cleared.originAbilityAllocation, {source, increases: {}});
  assert.deepEqual(allocationState(cleared, plan), {tokens: {}, remaining: 3});
});

test('moving one token directly changes the selected pack choice for a complete distribution', () => {
  const built = {...start, choices: {...start.choices, root: ['split'], child: ['str-dex']}};
  const spread = withAllocation(built, plan, 'wis', 'B');
  assert.deepEqual(spread.choices, {training: ['retained'], root: ['spread'], otherChild: ['all']});
  assert.deepEqual(allocationState(spread, plan), {tokens: {A: 'str', B: 'wis', C: 'dex'}, remaining: 0});
  const partial = withAllocation(spread, plan, 'wis', 'B');
  assert.deepEqual(partial.choices, start.choices);
  assert.deepEqual(partial.originAbilityAllocation, {source, increases: {str: 1, dex: 1}});
});

test('legal completions cap increases at two and require an eligible ability', () => {
  const partial = withAllocation(withAllocation(start, plan, 'str', 'A'), plan, 'str', 'B');
  assert.equal(canAllocate(partial, plan, 'str', 'C'), false);
  assert.equal(canAllocate(partial, plan, 'cha', 'C'), false);
  assert.equal(withAllocation(partial, plan, 'str', 'C'), partial);
  const finished = withAllocation(partial, plan, 'dex', 'C');
  assert.equal(canAllocate(finished, plan, 'wis', 'C'), true);
  assert.equal(canAllocate(finished, plan, 'dex', 'C'), true);
  assert.equal(canAllocate({...partial, abilities: {method: 'physical-rolls', scores: {str: 19}}}, plan, 'dex', 'C'), false);
});

test('legacy drafts infer a fixed token order from the authorized distribution', () => {
  const partial = {...start, originAbilityAllocation: {source, increases: {dex: 1, str: 1}}};
  assert.deepEqual(allocationState(partial, plan), {tokens: {A: 'str', B: 'dex'}, remaining: 1});
  const complete = {...start, choices: {...start.choices, root: ['split'], child: ['str-dex']}};
  assert.deepEqual(allocationState(complete, plan), {tokens: {A: 'str', B: 'str', C: 'dex'}, remaining: 0});
  assert.deepEqual(allocationState({...complete, originAbilityTokens: {A: 'wis'}}, plan), allocationState(complete, plan));
});

test('a background revision change drops the pending distribution and its token assignments', () => {
  const partial = withAllocation(start, plan, 'str', 'C');
  const updated = withOrigin(partial, 'background', {...source, revision: 2}, []);
  assert.equal(updated.originAbilityAllocation, undefined);
  assert.equal(updated.originAbilityTokens, undefined);
  assert.deepEqual(allocationState(updated, plan), {tokens: {}, remaining: 3});
});
