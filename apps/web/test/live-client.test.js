import assert from 'node:assert/strict';
import test from 'node:test';
import { createLiveClient } from '../src/live/client.ts';

const first = '00000000-0000-4000-8000-000000000001';
const second = '00000000-0000-4000-8000-000000000002';
const session = '00000000-0000-4000-8000-000000000003';
const recipient = '00000000-0000-4000-8000-000000000004';
const cursorA = '00000000-0000-4000-8000-000000000005';
const cursorB = '00000000-0000-4000-8000-000000000006';
const notice = {
  id: '00000000-0000-4000-8000-000000000007',
  senderName: 'Ada Verdi',
  message: 'Tira per individuare la trappola.',
  createdAt: '2026-12-01T10:00:00Z',
};

const sync = (campaignId, options = {}) => ({
  campaignId,
  sessionId: session,
  ...options.context,
  sync: {
    mode: 'snapshot',
    cursor: cursorA,
    events: [],
    notifications: [],
    ...options.sync,
  },
});

class TestSocket {
  listeners = new Map();
  requests = [];
  connected = false;
  active = false;

  on(event, handler) {
    this.listeners.set(event, handler);
    return this;
  }

  receive(event, data) {
    this.listeners.get(event)?.(data);
  }

  connect() {
    this.connected = true;
    this.active = true;
    this.receive('connect');
    return this;
  }

  disconnect() {
    this.connected = false;
    this.active = false;
    this.receive('disconnect', 'io client disconnect');
    return this;
  }

  emit(event, sent, acknowledge) {
    if (acknowledge) {
      this.requests.push({
        event,
        sent,
        resolve: (value) => acknowledge(null, value),
        reject: (error) => acknowledge(error),
      });
    }
    return this;
  }

  timeout() {
    return this;
  }

  emitWithAck(event, sent) {
    const { promise, resolve, reject } = Promise.withResolvers();
    this.requests.push({ event, sent, resolve, reject });
    return promise;
  }

  next(event) {
    const request = this.requests.shift();
    assert.equal(request?.event, event);
    return request;
  }
}

function fixture(t) {
  const sockets = [];
  let state;
  let invalidSessions = 0;
  const live = createLiveClient({
    createSocket() {
      const socket = new TestSocket();
      sockets.push(socket);
      return socket;
    },
    onChange(next) { state = next; },
    onSessionInvalid() { invalidSessions++; },
  });
  t.after(() => live.stop());

  return {
    live,
    get state() { return state; },
    get socket() { return sockets.at(-1); },
    get invalidSessions() { return invalidSessions; },
  };
}

test('reconnects with the campaign cursor and replaces the previously authorized inbox', async (t) => {
  const app = fixture(t);
  app.live.select(first);
  app.socket.next('subscribe').resolve({ ok: true, data: sync(first, { sync: { notifications: [notice] } }) });
  await Promise.resolve();
  assert.equal(app.state.status, 'ready');
  assert.deepEqual(app.state.notifications, [notice]);

  app.socket.connected = false;
  app.socket.receive('disconnect', 'transport close');
  assert.equal(app.state.status, 'reconnecting');
  assert.deepEqual(app.state.notifications, []);

  app.socket.connect();
  const subscribe = app.socket.next('subscribe');
  assert.deepEqual(subscribe.sent, { protocolVersion: 1, campaignId: first, cursor: cursorA });
  subscribe.resolve({ ok: true, data: sync(first, { sync: {
    mode: 'replay',
    cursor: cursorB,
    events: [{ cursor: cursorB, kind: 'membership.changed' }],
    notifications: [],
  } }) });
  await Promise.resolve();
  assert.equal(app.state.status, 'ready');
  assert.deepEqual(app.state.invalidation.kinds, ['membership.changed']);
  assert.deepEqual(app.state.notifications, []);
});

for (const kind of [null, 'notifications.changed']) {
  test(`an acknowledged reconnect restores campaign views once on ${kind ?? 'empty'} replay`, (t) => {
    const app = fixture(t);
    app.live.select(first);
    app.socket.next('subscribe').resolve({ ok: true, data: sync(first) });
    const initialRevision = app.state.invalidation.revision;
    app.socket.disconnect();
    assert.equal(app.state.status, 'reconnecting');
    app.socket.connect();
    const subscribe = app.socket.next('subscribe');
    assert.equal(subscribe.sent.cursor, cursorA);
    assert.equal(app.state.status, 'synchronizing');
    assert.equal(app.state.invalidation.revision, initialRevision);

    const data = sync(first, { sync: {
      mode: 'replay', cursor: kind ? cursorB : cursorA,
      events: kind ? [{ cursor: cursorB, kind }] : [],
    } });
    subscribe.resolve({ ok: true, data });
    assert.equal(app.state.status, 'ready');
    const restored = app.state.invalidation;
    assert.ok(restored.revision > initialRevision);
    assert.equal(restored.reset, true);

    app.socket.receive('sync', data);
    assert.equal(app.state.invalidation.revision, restored.revision);
  });
}

test('rejected reconnect keeps a revoked member out of the campaign', (t) => {
  const app = fixture(t);
  app.live.select(first);
  app.socket.next('subscribe').resolve({ ok: true, data: sync(first) });
  app.socket.disconnect();
  app.socket.connect();
  app.socket.next('subscribe').resolve({ ok: false, error: { code: 'not_found' } });
  assert.equal(app.state.status, 'revoked');
  app.socket.receive('sync', sync(first));
  assert.equal(app.state.status, 'revoked');
  assert.deepEqual(app.state.notifications, []);
});

test('applies idle campaign snapshots and deduplicates replayed invalidations', async (t) => {
  const app = fixture(t);
  app.live.select(first);
  const idle = { sessionId: null };
  app.socket.next('subscribe').resolve({ ok: true, data: sync(first, { context: idle }) });
  await Promise.resolve();
  assert.equal(app.state.sessionId, null);
  assert.equal(app.state.invalidation.reset, true);

  const changed = sync(first, { context: idle, sync: {
    mode: 'replay',
    cursor: cursorB,
    events: [{ cursor: cursorB, kind: 'module.changed' }],
  } });
  app.socket.receive('sync', changed);
  assert.deepEqual(app.state.invalidation.kinds, ['module.changed']);
  const revision = app.state.invalidation.revision;
  app.socket.receive('sync', changed);
  assert.equal(app.state.invalidation.revision, revision);
});

test('accepts a presence push delivered in the same polling batch as the subscribe acknowledgement', async (t) => {
  const app = fixture(t);
  app.live.select(first);
  const players = [{ accountId: recipient, displayName: 'Neris' }];
  app.socket.next('subscribe').resolve({ ok: true, data: sync(first) });
  app.socket.receive('presence', { campaignId: first, sessionId: session, players });
  await Promise.resolve();
  assert.deepEqual(app.state.onlinePlayers, players);
});

test('discards late sync, presence and acknowledgements from a previously selected campaign', async (t) => {
  const app = fixture(t);
  app.live.select(first);
  const oldSocket = app.socket;
  const oldSubscribe = oldSocket.next('subscribe');
  app.live.select(second);
  app.socket.next('subscribe').resolve({ ok: true, data: sync(second) });
  await Promise.resolve();

  oldSubscribe.resolve({ ok: true, data: sync(first, { sync: { notifications: [notice] } }) });
  oldSocket.receive('sync', sync(first, { sync: { notifications: [notice] } }));
  oldSocket.receive('presence', { campaignId: first, sessionId: session, players: [{ accountId: recipient, displayName: 'Neris' }] });
  await Promise.resolve();

  assert.equal(app.state.campaignId, second);
  assert.deepEqual(app.state.notifications, []);
  assert.equal(app.state.onlinePlayers, null);
});

test('clears live notices and presence immediately after revocation', async (t) => {
  const app = fixture(t);
  app.live.select(first);
  app.socket.next('subscribe').resolve({ ok: true, data: sync(first, { sync: { notifications: [notice] } }) });
  await Promise.resolve();

  const players = [{ accountId: recipient, displayName: 'Neris' }];
  app.socket.receive('presence', { campaignId: first, sessionId: session, players });
  assert.deepEqual(app.state.onlinePlayers, players);
  app.socket.receive('revoked', { campaignId: first, reason: 'campaign_access_lost' });
  assert.equal(app.state.status, 'revoked');
  assert.equal(app.state.sessionId, null);
  assert.equal(app.state.onlinePlayers, null);
  assert.deepEqual(app.state.notifications, []);
  assert.equal(app.state.invalidation.reset, true);

  app.socket.receive('sync', sync(first, { sync: { notifications: [notice] } }));
  assert.deepEqual(app.state.notifications, []);
});

test('a session invalidation clears live data and revalidates the signed-in account', async (t) => {
  const app = fixture(t);
  app.live.select(first);
  app.socket.next('subscribe').resolve({ ok: true, data: sync(first, { sync: { notifications: [notice] } }) });
  await Promise.resolve();

  app.socket.receive('revoked', { campaignId: null, reason: 'session_invalid' });
  assert.deepEqual(app.state.notifications, []);
  assert.equal(app.invalidSessions, 1);
});

test('session replacement drops old presence and notices within the selected campaign', async (t) => {
  const app = fixture(t);
  app.live.select(first);
  app.socket.next('subscribe').resolve({ ok: true, data: sync(first, { sync: { notifications: [notice] } }) });
  await Promise.resolve();
  const players = [{ accountId: recipient, displayName: 'Neris' }];
  app.socket.receive('presence', { campaignId: first, sessionId: session, players });

  const nextSession = '00000000-0000-4000-8000-000000000009';
  app.socket.receive('sync', sync(first, { context: { sessionId: nextSession } }));
  app.socket.receive('presence', { campaignId: first, sessionId: session, players });
  assert.equal(app.state.sessionId, nextSession);
  assert.deepEqual(app.state.notifications, []);
  assert.equal(app.state.onlinePlayers, null);
});

test('a command can be retried exactly and its revision conflict remains a domain outcome', async (t) => {
  const app = fixture(t);
  app.live.select(first);
  app.socket.next('subscribe').resolve({ ok: true, data: sync(first) });
  await Promise.resolve();

  const command = {
    protocolVersion: 1,
    commandId: '00000000-0000-4000-8000-000000000008',
    type: 'notification.send',
    expectedRevision: null,
    payload: { recipientId: recipient, message: 'Tira per la prova.' },
  };
  const lost = app.live.send(first, session, command);
  const initialAttempt = app.socket.next('command');
  initialAttempt.reject(new Error('operation has timed out'));
  await assert.rejects(lost, { code: 'uncertain' });

  const retried = app.live.send(first, session, command);
  const secondAttempt = app.socket.next('command');
  assert.deepEqual(initialAttempt.sent, { ...command, campaignId: first, sessionId: session });
  assert.deepEqual(secondAttempt.sent, initialAttempt.sent);
  const response = {
    protocolVersion: 1,
    commandId: command.commandId,
    status: 'conflict',
    revision: cursorB,
    error: { code: 'revision_conflict', message: 'La revisione è cambiata.' },
  };
  secondAttempt.resolve({ ok: true, data: response });
  assert.deepEqual(await retried, response);
});
