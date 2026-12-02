import assert from 'node:assert/strict';
import test from 'node:test';
import { damageDraft, hpInteger, previewMatches } from '../src/game/hp-model.ts';

const part = (type, amount, finalAmount) => ({type, amount, finalAmount});

test('damage preserves typed and generic totals and rejects a repeated type', () => {
  const parts = [part('fire', 7), part('generic', 4)];
  assert.deepEqual(damageDraft('original', parts, false), {
    kind: 'damage', basis: 'original', parts: [{type: 'fire', amount: 7}, {type: 'generic', amount: 4}],
  });
  assert.equal(damageDraft('original', [part('fire', 7), part('fire', 4)], false), null);
});

test('DM overrides keep originals and match each typed line, including immunity', () => {
  assert.deepEqual(damageDraft('original', [part('fire', 7, 0), part('cold', 4, 6)], true), {
    kind: 'damage', basis: 'original', parts: [{type: 'fire', amount: 7}, {type: 'cold', amount: 4}],
    overrideFinal: [0, 6],
  });
  assert.equal(damageDraft('original', [part('fire', 7)], true), null);
  assert.equal(damageDraft('final', [part('fire', 7, 0)], true), null);
});

test('PF values accept whole uint32 quantities and exclude missing or fractional values', () => {
  for (const value of [0, 4_294_967_295]) assert.equal(hpInteger(value), true);
  for (const value of [-1, 0.5, 4_294_967_296, undefined, NaN]) assert.equal(hpInteger(value), false);
});

test('an accepted preview requires the same enrollment, revision, session and damage inputs', () => {
  const source = {revision: 10, sessionId: 'live', membershipEpoch: 'enrolled', operation: damageDraft('original', [part('fire', 7)], false)};
  assert.equal(previewMatches(source, {revision: 10, sessionId: 'live', membershipEpoch: 'enrolled'}, source.operation), true);
  assert.equal(previewMatches(source, {...source, revision: 11}, source.operation), false);
  assert.equal(previewMatches(source, {...source, sessionId: null}, source.operation), false);
  assert.equal(previewMatches(source, {...source, membershipEpoch: 'reenrolled'}, source.operation), false);
  assert.equal(previewMatches(source, source, {...source.operation, basis: 'final'}), false);
  assert.equal(previewMatches(source, source, null), false);
});
