import assert from 'node:assert/strict';
import test from 'node:test';
import { createNetworkMonitor } from '../src/network-monitor.ts';

const ready = {
  kind: 'ready',
  status: {
    protocolVersion: 1,
    correlationId: '00000000-0000-4000-8000-000000000001',
    release: { version: '0.1.0', revision: '0123456789abcdef0123456789abcdef01234567' },
  },
};

test('shows offline immediately and ignores a timed-out check from before reconnection', async () => {
  const calls = [];
  let snapshot;
  const monitor = createNetworkMonitor({
    check(signal) {
      const { promise, resolve } = Promise.withResolvers();
      calls.push({ signal, resolve });
      return promise;
    },
    onChange(state) { snapshot = state; },
  });

  const initialCheck = monitor.refresh();
  calls[0].resolve(ready);
  await initialCheck;
  assert.equal(snapshot.serverCheck.kind, 'ready');

  const obsoleteCheck = monitor.refresh();
  await monitor.refresh();
  assert.equal(calls.length, 2);

  monitor.setOnline(false);
  assert.equal(snapshot.browserOffline, true);
  assert.equal(snapshot.checking, false);
  assert.equal(snapshot.serverCheck, undefined);
  assert.equal(calls[1].signal.aborted, true);
  await monitor.refresh();
  assert.equal(calls.length, 2);

  monitor.setOnline(true);
  assert.equal(snapshot.browserOffline, false);
  assert.equal(snapshot.checking, true);
  assert.equal(calls.length, 3);

  calls[2].resolve(ready);
  await Promise.resolve();
  const recovered = snapshot;
  assert.equal(recovered.serverCheck.kind, 'ready');
  assert.equal(recovered.checking, false);

  calls[1].resolve({ kind: 'timeout' });
  await obsoleteCheck;
  assert.equal(snapshot, recovered);
});

test('reports an unreachable server while the browser is online', async () => {
  let snapshot;
  const monitor = createNetworkMonitor({
    check: async () => ({ kind: 'unreachable' }),
    onChange(state) { snapshot = state; },
  });

  await monitor.refresh();
  assert.equal(snapshot.browserOffline, false);
  assert.equal(snapshot.serverCheck.kind, 'unreachable');
  assert.equal(snapshot.checking, false);
  assert.ok(snapshot.checkedAt instanceof Date);
});

test('aborts the current check and discards its result after stopping', async () => {
  const { promise, resolve } = Promise.withResolvers();
  let activeSignal;
  let snapshot;
  const monitor = createNetworkMonitor({
    check(signal) {
      activeSignal = signal;
      return promise;
    },
    onChange(state) { snapshot = state; },
  });

  const request = monitor.refresh();
  const pending = snapshot;
  monitor.stop();
  assert.equal(activeSignal.aborted, true);
  resolve(ready);
  await request;
  assert.equal(snapshot, pending);
});
