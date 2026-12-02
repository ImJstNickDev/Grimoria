import assert from 'node:assert/strict';
import test from 'node:test';
import { newCommandId } from '../src/game/command.ts';

test('commands receive an RFC 4122 version 4 ID on LAN HTTP without crypto.randomUUID', t => {
  const original = Object.getOwnPropertyDescriptor(crypto, 'randomUUID');
  Object.defineProperty(crypto, 'randomUUID', { configurable: true, value: undefined });
  t.after(() => {
    if (original) Object.defineProperty(crypto, 'randomUUID', original);
    else delete crypto.randomUUID;
  });
  const id = newCommandId();
  assert.match(id, /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u);
  assert.notEqual(newCommandId(), id);
});
