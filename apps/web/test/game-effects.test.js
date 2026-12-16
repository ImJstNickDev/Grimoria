import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { effectDurationLabel, reductionAmountBounds, validReductionAmount } from '../src/game/runtime/effect-model.ts';

test('effetti: il residuo sospeso resta Attivo e l’ultimo round ha un testo distinto', () => {
  assert.deepEqual(effectDurationLabel({status: 'counting', roundsRemaining: 3, anchor: 'activatorReturn'}), {label: '3 round', expiring: false});
  assert.deepEqual(effectDurationLabel({status: 'counting', roundsRemaining: 1, anchor: 'turnEnd'}), {label: 'Ultimo round', expiring: true});
  assert.deepEqual(effectDurationLabel({status: 'suspended', roundsRemaining: 3, anchor: 'turnStart'}), {label: 'Attivo', expiring: false});
  assert.deepEqual(effectDurationLabel(), {label: 'Attivo', expiring: false});
});

const legacy = {version: 1, stat: 'hpMaximum', restoration: 'long', minimum: 10, maximumAmount: 24};

test('physical reduction bounds are inclusive and independent of the stat floor', () => {
  const profile = {...legacy, minimumAmount: 4};
  assert.deepEqual(reductionAmountBounds(profile), {min: 4, max: 24, hint: 'Da 4 a 24'});
  for (const amount of [4, 12, 24]) assert.equal(validReductionAmount(amount, profile), true);
  for (const amount of [undefined, NaN, 0, 3, 4.5, 25]) assert.equal(validReductionAmount(amount, profile), false);
});

test('legacy stored reductions and profiles with only a minimum keep their bounds', () => {
  assert.deepEqual(reductionAmountBounds(legacy), {min: 1, max: 24, hint: 'Da 1 a 24'});
  assert.equal(validReductionAmount(1, legacy), true);
  assert.equal(validReductionAmount(1), true);
  assert.equal(validReductionAmount(4294967296), false);
  const profile = {...legacy, minimumAmount: 4, maximumAmount: undefined};
  assert.deepEqual(reductionAmountBounds(profile), {min: 4, max: 4294967295, hint: 'Almeno 4'});
  assert.equal(validReductionAmount(4294967295, profile), true);
});
