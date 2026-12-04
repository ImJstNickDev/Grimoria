import test from 'node:test';
import assert from 'node:assert/strict';
import { currentTurnNotice, movementText, parseMovement } from '../src/combat/presentation.ts';

test('Combat notices are based on authorized active participants', () => {
  const participants = [
    { id: 'hero', kind: 'character', name: 'Dorian', own: true, rowId: 'one' },
    { id: 'owl', kind: 'familiar', name: 'Ombra', own: true, rowId: 'two' },
    { id: 'ally', kind: 'character', name: 'Puizza', rowId: 'three' },
  ];
  assert.equal(currentTurnNotice(participants, 'one'), 'È il tuo turno');
  assert.equal(currentTurnNotice(participants, 'two'), 'È il turno del tuo famiglio');
  assert.equal(currentTurnNotice(participants, 'three'), 'Turno di Puizza');
  assert.equal(currentTurnNotice(participants, null), 'Combattimento in corso');
});

test('Combat movement applies the same feet-to-meters convention as the sheet', () => {
  assert.equal(movementText(30), '9 m');
  assert.equal(movementText(15), '4,5 m');
  assert.equal(parseMovement('1,5'), 5);
  assert.equal(parseMovement('4.5'), 15);
  assert.equal(parseMovement('0,35'), undefined);
  assert.equal(parseMovement('9x'), undefined);
});
