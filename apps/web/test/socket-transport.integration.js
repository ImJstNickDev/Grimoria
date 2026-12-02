import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { test } from 'node:test';
import { io } from 'socket.io-client';

const base = new URL(process.env.GRIMORIA_SOCKET_TEST_URL).origin;
const password = 'Synthetic test passphrase #7';
const protocolVersion = 1;
const settle = 6_000;

async function request(path, { method = 'GET', body, cookie, status = 200 } = {}) {
    const response = await fetch(`${base}/api/v1${path}`, {
        method,
        headers: {
            origin: base,
            ...(body === undefined ? {} : { 'content-type': 'application/json' }),
            ...(cookie ? { cookie } : {}),
        },
        body: JSON.stringify(body),
    });
    const value = response.status === 204 ? null : await response.json();
    assert.equal(response.status, status, `${method} ${path}: ${JSON.stringify(value)}`);
    return { value, cookie: response.headers.get('set-cookie')?.split(';')[0] };
}

function waitFor(socket, event, predicate = () => true, timeout = settle) {
    return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
            socket.off(event, receive);
            reject(new Error(`Did not receive relevant ${event} event`));
        }, timeout);
        function receive(payload) {
            if (!predicate(payload)) return;
            clearTimeout(timer);
            socket.off(event, receive);
            resolve(payload);
        }
        socket.on(event, receive);
    });
}

function socketFor(t, cookie, options) {
    const socket = io(base, {
        path: '/socket.io',
        autoConnect: false,
        reconnection: false,
        extraHeaders: { origin: base, ...(cookie ? { cookie } : {}) },
        ...options,
    });
    t.after(() => socket.close());
    return socket;
}

async function connect(t, cookie, options) {
    const socket = socketFor(t, cookie, options);
    const ready = waitFor(socket, 'connect');
    socket.connect();
    await ready;
    return socket;
}

function ack(socket, event, data) {
    return socket.timeout(settle).emitWithAck(event, { protocolVersion, ...data });
}

function successful(reply) {
    assert.equal(reply.ok, true, JSON.stringify(reply));
    return reply.data;
}

function watch(socket, ...events) {
    const messages = [];
    for (const event of events) socket.on(event, (message) => messages.push(message));
    return messages;
}

function heartbeat(t, socket, campaignId) {
    const timer = setInterval(() => socket.emit('heartbeat', { protocolVersion, campaignId }), 5_000);
    t.after(() => clearInterval(timer));
}

async function joinCampaign(owner, campaignId, cookie, role = 'player') {
    const invite = await request(`/campaigns/${campaignId}/invites`, {
        method: 'POST', cookie: owner, body: { role }, status: 201,
    });
    await request('/campaign-invites/accept', { method: 'POST', cookie, body: { token: invite.value.token } });
}

async function makeAccount(owner, campaignId, username, name) {
    const authInvite = await request('/admin/invites', {
        method: 'POST', cookie: owner, body: { maxUses: 1, expiresInHours: 1 }, status: 201,
    });
    const account = await request('/auth/register', {
        method: 'POST', body: { token: authInvite.value.token, username, name, password }, status: 201,
    });
    await joinCampaign(owner, campaignId, account.cookie);
    return account;
}

test('Engine.IO blocks a foreign Origin at the transport path', async () => {
    const response = await fetch(`${base}/socket.io/?EIO=4&transport=polling`, {
        headers: { origin: 'https://unrelated.test' },
    });
    assert.equal(response.status, 403);
});

test('Socket.IO ignores claimed identity without an authenticated session cookie', async (t) => {
    const socket = socketFor(t, null, { auth: { accountId: randomUUID(), role: 'owner' } });
    const denied = waitFor(socket, 'connect_error');
    socket.connect();
    assert.equal((await denied).message, 'session_invalid');
    assert.equal(socket.connected, false);
});

test('authorized Socket.IO clients converge with filtered delivery and revocation', async (t) => {
    const owner = await request('/setup', {
        method: 'POST', body: {
            token: process.env.GRIMORIA_SOCKET_TEST_TOKEN, username: 'owner', name: 'Owner', password,
        }, status: 201,
    });
    const primary = await request('/campaigns', {
        method: 'POST', cookie: owner.cookie, body: { name: 'Synthetic campaign' }, status: 201,
    });
    const { id: campaignId } = primary.value;
    const foreign = await request('/campaigns', {
        method: 'POST', cookie: owner.cookie, body: { name: 'Foreign campaign' }, status: 201,
    });
    const player = await makeAccount(owner.cookie, campaignId, 'pilot', 'Private Player Account');
    const observer = await makeAccount(owner.cookie, campaignId, 'observer', 'Observer');
    await joinCampaign(owner.cookie, foreign.value.id, observer.cookie);
    const secondDevice = await request('/auth/login', {
        method: 'POST', body: { username: 'pilot', password },
    });
    const dm = await connect(t, owner.cookie, { transports: ['websocket'] });
    let one = await connect(t, player.cookie);
    const two = await connect(t, secondDevice.cookie, { transports: ['polling'] });
    const other = await connect(t, observer.cookie);

    const crossCampaign = await ack(one, 'subscribe', { campaignId: foreign.value.id });
    assert.equal(crossCampaign.ok, false);
    assert.equal(crossCampaign.error.code, 'not_found');
    assert.equal((await one.timeout(settle).emitWithAck('subscribe', { protocolVersion: 999, campaignId })).ok, false);
    const idle = successful(await ack(one, 'subscribe', { campaignId }));
    assert.equal(idle.sessionId, null);
    assert.equal(idle.sync.mode, 'snapshot');
    assert.deepEqual(idle.sync.notifications, []);
    const idleProjection = waitFor(one, 'sync', (state) => state.sync.cursor !== idle.sync.cursor);
    await request(`/campaigns/${campaignId}/identity`, {
        method: 'PUT', cookie: player.cookie, body: { mode: 'alias', alias: 'Strider' },
    });
    assert.equal((await idleProjection).sessionId, null);

    successful(await ack(dm, 'subscribe', { campaignId }));
    heartbeat(t, dm, campaignId);
    successful(await ack(two, 'subscribe', { campaignId }));
    heartbeat(t, two, campaignId);
    successful(await ack(other, 'subscribe', { campaignId }));
    heartbeat(t, other, campaignId);
    const observerMessages = watch(other, 'sync', 'presence', 'revoked');
    const observerStart = waitFor(other, 'sync', (state) => state.sessionId !== null);
    const livePush = waitFor(one, 'sync', (state) => state.sessionId !== null);
    const online = waitFor(dm, 'presence', ({ players }) => players.some(({ accountId }) => accountId === player.value.id));
    const opened = await request(`/campaigns/${campaignId}/sessions`, {
        method: 'POST', cookie: owner.cookie, body: {},
    });
    const sessionId = opened.value.id;
    const started = await livePush;
    assert.equal(started.sessionId, sessionId);
    const observerState = await observerStart;
    const roster = await online;
    assert.deepEqual(roster.players.filter(({ accountId }) => accountId === player.value.id), [
        { accountId: player.value.id, displayName: 'Strider' },
    ]);
    assert.doesNotMatch(JSON.stringify(roster), /Private Player Account/);

    const outgoing = {
        campaignId, sessionId, commandId: randomUUID(), type: 'notification.send',
        expectedRevision: null, payload: { recipientId: player.value.id, message: 'A private synthetic message' },
    };
    assert.equal((await ack(other, 'command', outgoing)).error.code, 'forbidden');
    const targetMessage = waitFor(two, 'sync', ({ sync }) => sync.notifications.length === 1);
    const applied = successful(await ack(dm, 'command', outgoing));
    assert.equal(applied.status, 'applied');
    assert.deepEqual(successful(await ack(dm, 'command', outgoing)), applied);
    const conflict = successful(await ack(dm, 'command', { ...outgoing, commandId: randomUUID() }));
    assert.equal(conflict.status, 'conflict');
    const delivered = await targetMessage;
    assert.equal(delivered.sync.notifications[0].message, outgoing.payload.message);
    assert.equal(delivered.sync.notifications[0].id, applied.notificationId);
    assert.equal(delivered.sync.notifications[0].senderName, 'Owner');
    assert.equal(delivered.sync.notifications.length, 1);
    const observerRecovery = successful(await ack(other, 'subscribe', { campaignId, cursor: observerState.sync.cursor }));
    assert.equal(observerRecovery.sync.cursor, observerState.sync.cursor);
    assert.deepEqual(observerRecovery.sync.events, []);
    assert.deepEqual(observerRecovery.sync.notifications, []);

    one.disconnect();
    one = await connect(t, player.cookie);
    const rejoined = successful(await ack(one, 'subscribe', { campaignId, cursor: started.sync.cursor }));
    assert.equal(rejoined.sync.mode, 'replay');
    assert.equal(rejoined.sync.notifications.length, 1);
    const expiredCursor = successful(await ack(one, 'subscribe', { campaignId, cursor: randomUUID() }));
    assert.equal(expiredCursor.sync.mode, 'snapshot');
    assert.equal(expiredCursor.sync.notifications.length, 1);

    const reset = waitFor(dm, 'sync', ({ sync }) => sync.mode === 'snapshot');
    const refreshedPresence = waitFor(dm, 'presence', ({ players }) => players.some(
        ({ accountId, displayName }) => accountId === observer.value.id && displayName === 'Observer',
    ));
    await request(`/campaigns/${campaignId}/identity`, {
        method: 'PUT', cookie: observer.cookie, body: { mode: 'account', alias: 'Unused alias' },
    });
    await reset;
    await refreshedPresence;

    const presenceAfterOneDisconnect = watch(dm, 'presence');
    one.disconnect();
    // Force a roster refresh so the assertion proves second-device aggregation after disconnect.
    const stillOnline = waitFor(dm, 'presence');
    successful(await ack(dm, 'subscribe', { campaignId }));
    assert.ok((await stillOnline).players.some(({ accountId }) => accountId === player.value.id));
    assert.ok(presenceAfterOneDisconnect.every(({ players }) => players.some(({ accountId }) => accountId === player.value.id)));

    const expired = waitFor(two, 'revoked', ({ reason }) => reason === 'session_invalid');
    const offline = waitFor(dm, 'presence', ({ players }) => players.every(({ accountId }) => accountId !== player.value.id));
    await request('/auth/logout', { method: 'POST', cookie: secondDevice.cookie, body: {}, status: 204 });
    assert.equal((await expired).campaignId, null);
    await offline;
    const stale = socketFor(t, secondDevice.cookie, { transports: ['websocket'] });
    const denied = waitFor(stale, 'connect_error');
    stale.connect();
    assert.equal((await denied).message, 'session_invalid');

    const memberLost = waitFor(other, 'revoked');
    await request(`/campaigns/${campaignId}/members/${observer.value.id}`, {
        method: 'DELETE', cookie: owner.cookie, status: 204,
    });
    assert.deepEqual(await memberLost, { campaignId, reason: 'campaign_access_lost' });
    assert.equal((await ack(other, 'subscribe', { campaignId })).error.code, 'not_found');
    assert.equal(successful(await ack(other, 'subscribe', { campaignId: foreign.value.id })).sessionId, null);
    assert.ok(observerMessages.some(({ sessionId: received }) => received === sessionId));
    assert.doesNotMatch(JSON.stringify(observerMessages), /notifications\.changed|Private Player Account|private synthetic message|senderName/);
    assert.ok(observerMessages.every((message) => !message.players && !message.sync?.notifications.length));

    const withoutHeartbeat = await connect(t, player.cookie);
    const leaseEnded = waitFor(withoutHeartbeat, 'revoked', ({ reason }) => reason === 'heartbeat_expired', 35_000);
    const becamePresent = waitFor(dm, 'presence', ({ players }) => players.some(({ accountId }) => accountId === player.value.id));
    successful(await ack(withoutHeartbeat, 'subscribe', { campaignId }));
    await becamePresent;
    const disappeared = waitFor(dm, 'presence', ({ players }) => players.every(({ accountId }) => accountId !== player.value.id), 35_000);
    assert.deepEqual(await leaseEnded, { campaignId, reason: 'heartbeat_expired' });
    await disappeared;
    assert.equal(withoutHeartbeat.connected, true);
    assert.equal((await ack(withoutHeartbeat, 'heartbeat', { campaignId })).error.code, 'not_found');

    const closedPush = waitFor(dm, 'sync', ({ sessionId: received }) => received === null);
    await request(`/campaigns/${campaignId}/sessions/${sessionId}/end`, {
        method: 'POST', cookie: owner.cookie, body: {}, status: 204,
    });
    assert.deepEqual((await closedPush).sync.notifications, []);
    assert.equal((await ack(dm, 'command', outgoing)).ok, false);

    await t.test('identity disclosure projects only for the current authorized recipient', async (scope) => {
        const { value: identityCampaign } = await request('/campaigns', {
            method: 'POST', cookie: owner.cookie, body: { name: 'Identity privacy' }, status: 201,
        });
        const identityCampaignId = identityCampaign.id;
        const path = `/campaigns/${identityCampaignId}`;
        await joinCampaign(owner.cookie, identityCampaignId, player.cookie);
        await joinCampaign(owner.cookie, identityCampaignId, observer.cookie);
        const excluded = await makeAccount(owner.cookie, identityCampaignId, 'excluded', 'Excluded account');
        const secret = 'Unpublished character name';
        const characters = await Promise.all([
            [player.cookie, secret],
            [observer.cookie, 'Recipient character'],
            [excluded.cookie, 'Excluded character'],
        ].map(async ([cookie, name]) => {
            const { value } = await request(`${path}/characters`, {
                method: 'POST', cookie, status: 201, body: { name },
            });
            await request(`${path}/characters/${value.id}/activate`, { method: 'POST', cookie, body: {} });
            return value;
        }));
        const subject = characters[0];
        await request(`${path}/identity`, {
            method: 'PUT', cookie: player.cookie, body: { mode: 'character', alias: 'Strider' },
        });
        const people = async (cookie) => (await request(`${path}/people`, { cookie })).value.people;
        const recipient = (await people(player.cookie)).find(({ accountId }) => accountId === observer.value.id);
        const target = await connect(scope, observer.cookie, { transports: ['websocket'] });
        const bystander = await connect(scope, excluded.cookie, { transports: ['websocket'] });
        const start = successful(await ack(target, 'subscribe', { campaignId: identityCampaignId }));
        const excludedStart = successful(await ack(bystander, 'subscribe', { campaignId: identityCampaignId }));
        const changes = watch(bystander, 'sync', 'presence', 'revoked');

        const disclosurePath = `${path}/characters/${subject.id}/disclosures`;
        const { value: configuration } = await request(disclosurePath, { cookie: player.cookie });
        const grant = {
            protocolVersion, commandId: randomUUID(), expectedMembershipEpoch: configuration.membershipEpoch,
            field: 'name', audience: 'character', targetId: recipient.revealTargetId,
        };
        const targetInvalidation = waitFor(target, 'sync', ({ sync }) => sync.cursor !== start.sync.cursor);
        await request(disclosurePath, { method: 'PUT', cookie: player.cookie, body: grant });
        const granted = await targetInvalidation;
        assert.equal(granted.sync.mode, 'snapshot');
        assert.doesNotMatch(JSON.stringify(granted), new RegExp(secret));
        const visible = (await people(observer.cookie)).find(({ accountId }) => accountId === player.value.id);
        assert.equal(visible.characterName, secret);
        assert.equal(visible.displayName, secret);
        assert.doesNotMatch(JSON.stringify(await people(excluded.cookie)), new RegExp(secret));
        const excludedUpdate = successful(await ack(bystander, 'subscribe', {
            campaignId: identityCampaignId, cursor: excludedStart.sync.cursor,
        }));
        assert.equal(excludedUpdate.sync.cursor, excludedStart.sync.cursor);
        assert.deepEqual(excludedUpdate.sync.events, []);

        target.disconnect();
        await request(disclosurePath, { method: 'DELETE', cookie: player.cookie, body: { ...grant, commandId: randomUUID() } });
        const returning = await connect(scope, observer.cookie);
        const reset = successful(await ack(returning, 'subscribe', {
            campaignId: identityCampaignId, cursor: granted.sync.cursor,
        }));
        assert.equal(reset.sync.mode, 'snapshot');
        assert.doesNotMatch(JSON.stringify(reset), new RegExp(secret));
        const hidden = (await people(observer.cookie)).find(({ accountId }) => accountId === player.value.id);
        assert.equal(hidden.characterName, undefined);
        assert.equal(hidden.displayName, 'Strider');
        assert.deepEqual((await request(`${path}/history`, { cookie: observer.cookie })).value.events, []);
        assert.deepEqual(changes, []);
    });
});
