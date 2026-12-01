import assert from 'node:assert/strict';
import test from 'node:test';
import { changePurchaseQuantity, formatCoins, formatCopper, nextPurchaseQuantity } from '../src/builder/steps/equipment.ts';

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
