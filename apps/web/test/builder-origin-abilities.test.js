import assert from 'node:assert/strict';
import test from 'node:test';
import { allocationState, canAllocate, withAllocation } from '../src/builder/origin-abilities.ts';

const source = {packId: 'ledger', packVersion: '1.0.0', entryId: 'background.ledger.scribe', revision: 1};
const plan = {
  source, eligible: ['str', 'dex', 'wis'], combinations: [
    {increases: {str: 2, dex: 1}, choices: {root: ['split'], child: ['str-dex']}},
    {increases: {str: 2, wis: 1}, choices: {root: ['split'], child: ['str-wis']}},
    {increases: {str: 1, dex: 1, wis: 1}, choices: {root: ['spread'], otherChild: ['all']}},
  ],
};
const start = {background: source, classes: [], abilities: {method: 'physical-rolls', scores: {str: 18}}, choices: {training: ['retained']}};

test('partial state keeps unrelated selections and completes with the pack IDs', () => {
  const partial = withAllocation(start, plan, 'dex', 1);
  assert.deepEqual(allocationState(partial, plan), {increases: {dex: 1}, remaining: 2});
  assert.deepEqual(partial.choices, start.choices);
  assert.deepEqual(partial.originAbilityAllocation, {source, increases: {dex: 1}});
  const finished = withAllocation(partial, plan, 'str', 2);
  assert.deepEqual(finished.choices, {training: ['retained'], root: ['split'], child: ['str-dex']});
  assert.deepEqual(allocationState(finished, plan), {increases: {str: 2, dex: 1}, remaining: 0});
  assert.deepEqual(finished.abilities, start.abilities);
});

test('clearing a complete choice is explicit and removes its nested group', () => {
  const built = {...start, choices: {...start.choices, root: ['split'], child: ['str-dex']}};
  const partial = withAllocation(built, plan, 'str', 0);
  assert.deepEqual(partial.choices, start.choices);
  const cleared = withAllocation(partial, plan, 'dex', 0);
  assert.deepEqual(cleared.originAbilityAllocation, {source, increases: {}});
  assert.equal(allocationState(cleared, plan).remaining, 3);
});

test('legal completions enforce the cap, budget, eligibility and allow reducing a full allocation', () => {
  const partial = withAllocation(start, plan, 'str', 2);
  assert.equal(canAllocate(partial, plan, 'dex', 2), false);
  assert.equal(canAllocate(partial, plan, 'cha', 1), false);
  const finished = withAllocation(partial, plan, 'dex', 1);
  assert.equal(canAllocate(finished, plan, 'wis', 1), false);
  assert.equal(canAllocate(finished, plan, 'dex', 0), true);
  const capped = {...start, abilities: {method: 'physical-rolls', scores: {str: 19}}};
  assert.equal(canAllocate(capped, plan, 'str', 2), false);
});

test('the pending vector is tied to the exact authorized background revision', () => {
  const partial = withAllocation(start, plan, 'str', 1);
  assert.deepEqual(allocationState({...partial, background: {...source, revision: 2}}, plan), {increases: {}, remaining: 3});
});
