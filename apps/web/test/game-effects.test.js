import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { effectDurationLabel } from '../src/game/runtime/effect-model.ts';

test('effetti: il residuo sospeso resta Attivo e l’ultimo round ha un testo distinto', () => {
  assert.deepEqual(effectDurationLabel({status: 'counting', roundsRemaining: 3, anchor: 'activatorReturn'}), {label: '3 round', expiring: false});
  assert.deepEqual(effectDurationLabel({status: 'counting', roundsRemaining: 1, anchor: 'turnEnd'}), {label: 'Ultimo round', expiring: true});
  assert.deepEqual(effectDurationLabel({status: 'suspended', roundsRemaining: 3, anchor: 'turnStart'}), {label: 'Attivo', expiring: false});
  assert.deepEqual(effectDurationLabel(), {label: 'Attivo', expiring: false});
});
