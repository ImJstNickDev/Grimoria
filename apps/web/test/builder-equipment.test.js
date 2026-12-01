import assert from 'node:assert/strict';
import test from 'node:test';
import { changePurchaseQuantity, equipmentChoiceComplete, equipmentChoiceSummaryStatus, equipmentSelectionStatus, formatCoins, formatCopper, formatPrice, nextPurchaseQuantity } from '../src/builder/steps/equipment.ts';

const packId = 'manual';
const packVersion = '1.0.0';
const reference = (entryId, revision = 1) => ({packId, packVersion, entryId, revision});
const torch = reference('equipment.torch');
const rope = reference('equipment.rope');
const revisedTorch = reference('equipment.torch', 2);

test('changing a purchase quantity preserves the other lines and exact revisions', () => {
  const lines = [{entry: torch, quantity: 2}, {entry: rope, quantity: 1}, {entry: revisedTorch, quantity: 1}];
  assert.deepEqual(changePurchaseQuantity(lines, torch, 3), [
    {entry: torch, quantity: 3}, {entry: rope, quantity: 1}, {entry: revisedTorch, quantity: 1},
  ]);
  assert.equal(lines[0].quantity, 2);
});

test('removing a purchase keeps the remaining lines', () => {
  assert.deepEqual(changePurchaseQuantity([{entry: torch, quantity: 1}, {entry: rope, quantity: 2}], torch, 0), [
    {entry: rope, quantity: 2},
  ]);
});

test('a newly selected kit awaiting evaluation has a neutral status', () => {
  const previous = ['kit'];
  assert.equal(equipmentSelectionStatus('funds', previous, true), 'selected');
  assert.equal(equipmentSelectionStatus('funds', ['funds'], false), 'active');
  assert.equal(equipmentSelectionStatus('funds', previous, false), 'review');
});

test('a complete kit choice retains all selected options within its limits', () => {
  const choice = {min: 1, max: 2, options: [{id: 'sword', available: true}, {id: 'bow', available: true}]};
  assert.equal(equipmentChoiceComplete(choice, ['sword'], ['sword']), true);
  assert.equal(equipmentChoiceComplete(choice, [], []), false);
  assert.equal(equipmentChoiceComplete(choice, ['bow'], ['sword']), false);
  assert.equal(equipmentChoiceComplete(choice, ['sword', 'bow'], ['sword']), false);
  assert.equal(equipmentChoiceComplete(choice, ['retired'], ['retired']), false);
});

test('a collapsed kit distinguishes a partial choice, pending evaluation, and a choice to review', () => {
  const choice = {min: 2, max: 2, options: [{id: 'sword', available: true}, {id: 'bow', available: true}]};
  assert.equal(equipmentChoiceSummaryStatus(choice, ['sword'], ['sword']), 'incomplete');
  assert.equal(equipmentChoiceSummaryStatus(choice, ['sword', 'bow'], ['sword'], true), 'pending');
  assert.equal(equipmentChoiceSummaryStatus(choice, ['sword', 'bow'], ['sword']), 'review');
  assert.equal(equipmentChoiceSummaryStatus(choice, ['retired'], []), 'review');
  assert.equal(equipmentChoiceSummaryStatus(choice, ['sword', 'bow'], ['sword', 'bow']), 'complete');
  assert.equal(equipmentChoiceSummaryStatus({...choice, options: [], equipmentNote: 'Choose with the Dungeon Master'}, [], []), 'complete');
});

test('formatting copper keeps fractional gold amounts and a visible shortfall', () => {
  assert.equal(formatCopper(106), '1 mo, 6 mr');
  assert.equal(formatCopper(-59), '−5 ma, 9 mr');
  assert.equal(formatCopper(0), '0 mr');
});


test('bulk pricing starts at one payable lot and repairs invalid old quantities', () => {
  assert.equal(nextPurchaseQuantity(0, 5), 5);
  assert.equal(nextPurchaseQuantity(3, 5), 5);
  assert.equal(nextPurchaseQuantity(5, 5), 10);
  assert.equal(nextPurchaseQuantity(5), 6);
});

test('fractional per-unit prices retain precision in Italian', () => {
  assert.equal(formatCoins({cp: 0.2}), '0,2 mr');
});

test('large copper quotes use gold while preserving the original denomination', () => {
  assert.deepEqual(formatPrice({amount: 4000000, originalAmount: '4000000', currency: 'cp', lotCopper: 4000000}), {
    unit: '40.000 mo', original: '4.000.000 mr', lot: undefined,
  });
  assert.equal(formatCopper(4000006), '40.000 mo, 6 mr');
  assert.equal(formatCoins({pp: 2, ep: 3, cp: 4000000}), '2 mp, 3 me, 4.000.000 mr');
});

test('fractional prices stay exact and expose the payable lot', () => {
  assert.deepEqual(formatPrice({amount: 0.2, originalAmount: '0.2', currency: 'cp', lotCopper: 1, quantityStep: 5}), {
    unit: '0,2 mr', original: '0,2 mr', lot: '5 per 1 mr',
  });
  assert.deepEqual(formatPrice({amount: 1.2625, originalAmount: '1.2625', currency: 'gp', lotCopper: 505, quantityStep: 4}), {
    unit: '1 mo, 2 ma, 6,25 mr', original: '1,2625 mo', lot: '4 per 5 mo, 5 mr',
  });
});
