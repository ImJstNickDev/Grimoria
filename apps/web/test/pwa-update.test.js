import assert from 'node:assert/strict';
import test from 'node:test';
import { createPwaUpdates } from '../src/pwa-update.ts';

const original = 'grimoria-shell-11111111111111111111';
const successor = 'grimoria-shell-22222222222222222222';

async function fixture() {
  const serviceWorker = new EventTarget();
  let blocked = false;
  let reloads = 0;
  let state;
  const requests = [];
  const newWorker = Object.assign(new EventTarget(), {
    postMessage: (data) => requests.push(data.type),
  });
  const registration = Object.assign(new EventTarget(), { installing: null, waiting: newWorker });
  const oldWorker = Object.assign(new EventTarget(), {
    postMessage() {},
  });
  Object.assign(serviceWorker, { controller: oldWorker, register: async () => registration });
  const updates = createPwaUpdates({ serviceWorker, shell: original, isBlocked: () => blocked,
    onChange: (value) => { state = value; }, reload: () => { reloads++; } });

  function activate(shell = successor) {
    registration.waiting = null;
    serviceWorker.controller = newWorker;
    serviceWorker.dispatchEvent(new Event('controllerchange'));
    serviceWorker.dispatchEvent(Object.assign(new Event('message'), {
      source: newWorker, data: { type: 'GRIMORIA_SHELL_STATUS', shell },
    }));
  }

  await updates.start();
  return { updates, activate, requests, setBlocked: (value) => { blocked = value; },
    state: () => state, reloads: () => reloads };
}

test('offers a waiting worker and only reloads the tab that chose to apply after it activates', async (context) => {
  const { updates, state, requests, activate, reloads } = await fixture();
  context.after(() => updates.stop());
  assert.equal(state().available, true);
  updates.apply();
  assert.deepEqual(requests, ['GRIMORIA_APPLY_UPDATE']);
  assert.equal(reloads(), 0);
  activate();
  assert.equal(reloads(), 1);
});

test('preserves other tabs and rechecks edits that started while an update was applying', async (context) => {
  const first = await fixture();
  const second = await fixture();
  context.after(() => { first.updates.stop(); second.updates.stop(); });
  first.setBlocked(true);
  first.updates.apply();
  assert.deepEqual(first.requests, []);
  first.setBlocked(false);
  first.updates.apply();
  first.setBlocked(true);
  first.activate();
  second.activate();
  assert.equal(first.reloads(), 0);
  assert.equal(second.reloads(), 0);
  assert.equal(first.state().available, true);
  assert.equal(second.state().available, true);
  first.setBlocked(false);
  first.updates.apply();
  assert.equal(first.reloads(), 1);
});


test('leaves the document in place when an update activates the same build after rollback', async (context) => {
  const { updates, activate, state, reloads } = await fixture();
  context.after(() => updates.stop());
  updates.apply();
  activate(original);
  assert.equal(reloads(), 0);
  assert.equal(state().available, false);
  assert.equal(state().applying, false);
});
