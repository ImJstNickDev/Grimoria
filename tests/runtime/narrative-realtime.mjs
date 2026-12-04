import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { cpus, release } from 'node:os';
import { join } from 'node:path';
import { io } from 'socket.io-client';
import { password } from '../builder/support.mjs';

const origin = new URL(process.env.GRIMORIA_PUBLIC_ORIGIN ?? 'http://127.0.0.1:18553');
assert.equal(origin.hostname, '127.0.0.1', 'Use a disposable local qualification instance');
const output = process.env.GRIMORIA_QA_OUT;
const fixtureFile = process.env.GRIMORIA_NARRATIVE_FIXTURE;
assert.ok(output && fixtureFile, 'Set GRIMORIA_QA_OUT and GRIMORIA_NARRATIVE_FIXTURE');
const { path, actors, sheets } = JSON.parse(await readFile(fixtureFile, 'utf8'));
const campaignId = path.split('/').at(-1);
const narrative = path + '/narrative';
const trials = Number(process.env.GRIMORIA_QA_PERFORMANCE_TRIALS ?? 30);
const warmup = 2;
const socketTimeout = 5_000;

async function request(path, { method = 'GET', body, cookie, status = 200, binary = false } = {}) {
    const response = await fetch(new URL('/api/v1' + path, origin), {
        method, headers: {
            origin: origin.origin,
            ...(cookie ? { cookie } : {}),
            ...(body === undefined ? {} : { 'content-type': 'application/json' }),
        },
        body: JSON.stringify(body),
    });
    const data = binary && response.ok ? Buffer.from(await response.arrayBuffer())
        : response.status === 204 ? undefined : await response.json();
    assert.equal(response.status, status, `${method} ${path}: ${JSON.stringify(data)}`);
    return { data, cookie: response.headers.get('set-cookie')?.split(';')[0] };
}

async function login(username) {
    const { cookie, data } = await request('/auth/login', { method: 'POST', body: { username, password } });
    assert.ok(cookie);
    return { id: data.id, cookie };
}

const value = async (path, actor, options = {}) => (
    await request(path, { ...options, cookie: actor?.cookie })
).data;
const get = (actor, suffix) => value(narrative + suffix, actor);
const command = (actor, payload) => ({
    protocolVersion: 1, commandId: randomUUID(), expectedMembershipEpoch: actor.epoch, ...payload,
});
const makeDraft = (actor, title, markdown, assetIds = []) => value(narrative + '/library', actor, {
    method: 'POST', body: command(actor, { content: { title, kind: 'markdown', markdown, assetIds } }),
});
const invalidationKind = (item) => item?.sync?.events?.map(event => event.kind) ?? [];

const connections = new Set();
const heartbeatTimers = new Set();

function waitFor(socket, event, predicate = () => true) {
    return new Promise((resolve, reject) => {
        function receive(payload) {
            if (!predicate(payload)) return;
            clearTimeout(timer);
            socket.off(event, receive);
            resolve({ payload, at: performance.now() });
        }
        const timer = setTimeout(() => {
            socket.off(event, receive);
            reject(new Error(`The peer did not receive ${event}`));
        }, socketTimeout);
        socket.on(event, receive);
    });
}

async function connect(actor, cursor) {
    const socket = io(origin.origin, {
        path: '/socket.io', transports: ['websocket'], autoConnect: false, reconnection: false,
        extraHeaders: { origin: origin.origin, cookie: actor.cookie },
    });
    connections.add(socket);
    const connected = waitFor(socket, 'connect');
    socket.connect();
    await connected;
    const ack = await socket.timeout(socketTimeout).emitWithAck('subscribe', {
        protocolVersion: 1, campaignId, ...(cursor ? { cursor } : {}),
    });
    assert.equal(ack.ok, true, JSON.stringify(ack));
    const received = [];
    actor.connection = { socket, state: ack.data, received, lastCursor: ack.data.sync.cursor };
    socket.on('sync', payload => {
        received.push(payload);
        actor.connection.lastCursor = payload.sync.cursor;
    });
    const timer = setInterval(() => {
        if (socket.connected) socket.emit('heartbeat', { protocolVersion: 1, campaignId });
    }, 5_000);
    heartbeatTimers.add(timer);
    return ack.data;
}

const watch = (actor, kind) => waitFor(actor.connection.socket, 'sync',
    payload => invalidationKind(payload).includes(kind));

function distribution(values) {
    const ranked = [...values].sort((a, b) => a - b);
    const round = number => Math.round(number * 10) / 10;
    const percentile = rank => ranked[Math.max(0, Math.ceil(ranked.length * rank) - 1)];
    return {
        count: ranked.length, p50: round(percentile(.50)), p95: round(percentile(.95)),
        min: round(ranked[0]), max: round(ranked.at(-1)),
    };
}

async function measure(operation) {
    const begin = performance.now();
    const result = await operation();
    const finishedAt = performance.now();
    return { result, finishedAt, duration: finishedAt - begin };
}

async function pageThrough(actor, endpoint, expectedCount) {
    const ids = new Set();
    const times = [];
    let cursor = '';
    for (let page = 0; page < 30; page++) {
        const { result, duration } = await measure(() =>
            get(actor, endpoint + (cursor ? '&before=' + encodeURIComponent(cursor) : '')));
        times.push(duration);
        for (const item of result.items) {
            assert.ok(!ids.has(item.id), 'A page repeated a visible item');
            ids.add(item.id);
        }
        cursor = result.nextCursor;
        if (!cursor) break;
    }
    assert.equal(cursor, null);
    assert.equal(ids.size, expectedCount);
    return { rows: ids.size, pages: times.length, latencyMs: distribution(times) };
}

async function createObserver(owner, dm) {
    const suffix = randomUUID().slice(0, 7);
    const invite = await value('/admin/invites', owner, {
        method: 'POST', body: { maxUses: 1, expiresInHours: 1 }, status: 201,
    });
    const { cookie, data } = await request('/auth/register', {
        method: 'POST', status: 201, body: {
            token: invite.token, username: 'observer-' + suffix, name: 'Sopravvissuto del faro', password,
        },
    });
    const observer = { id: data.id, cookie };
    const membership = await value(path + '/invites', dm, {
        method: 'POST', status: 201, body: { role: 'player' },
    });
    await value('/campaign-invites/accept', observer, { method: 'POST', body: { token: membership.token } });
    return observer;
}

try {
    const status = await value('/status');
    assert.equal(status.release.version, process.env.GRIMORIA_QA_RELEASE ?? '0.5.3');
    const [owner, dm, codm, a, b] = await Promise.all([
        'owner-synthetic', actors.dm.username, actors.secondDm.username,
        actors.guided.username, actors.transcribed.username,
    ].map(login));
    const excluded = await createObserver(owner, dm);
    a.characterId = sheets.guided.id;
    b.characterId = sheets.transcribed.id;
    const sheet = await value(path + '/characters/' + a.characterId + '/sheet', a);
    const expectedPerception = sheet.runtimeStatistics.values['skill.perception'].value;
    assert.ok(!sheet.runtimeStatistics.unverifiedChecks.includes('skill.perception'));
    const session = await value(path + '/sessions', dm, { method: 'POST', body: {} });
    for (const actor of [dm, codm, a, b, excluded]) {
        actor.epoch = (await get(actor, '/program')).membershipEpoch;
    }
    await Promise.all([dm, codm, a, b, excluded].map(actor => connect(actor)));
    assert.equal(a.connection.state.sessionId, session.id);

    async function publicationCommand(document, targets, notice = { mode: 'important' }) {
        const { programRevision } = await get(dm, '/program');
        const body = command(dm, {
            expectedProgramRevision: programRevision, documentId: document.id, revision: document.revision,
            source: 'draft', recipients: targets.map(({ id, characterId }) => ({
                accountId: id, characterId,
            })), notice,
        });
        return body;
    }
    const postProgram = body => value(narrative + '/program', dm, { method: 'POST', body });
    async function ask(label, mode = 'interactive') {
        return value(narrative + '/rolls', dm, {
            method: 'POST', body: command(dm, {
                kind: 'skill', stat: 'skill.perception', label, instructions: 'Osserva le figure sul molo.',
                recipients: [a.characterId], mode: 'advantage', dc: 19, publicDc: false,
                notice: { mode, priority: 50, dismissible: mode !== 'forced_dialog' },
            }),
        });
    }

    const file = await value(path + '/assets', dm, {
        method: 'POST', status: 201, body: {
            name: 'dispaccio-del-faro.txt', mediaType: 'text/plain',
            content: Buffer.from('Solo chi ha ricevuto il sigillo può aprire il dispaccio.').toString('base64'),
        },
    });
    const letter = await makeDraft(dm, 'Dispaccio per i custodi', 'La luce del faro resterà accesa.', [file.id]);
    const both = [watch(a, 'narrative.program'), watch(b, 'narrative.program')];
    const first = await postProgram(await publicationCommand(letter, [a, b], { mode: 'silent' }));
    await Promise.all(both);
    const originalA = await get(a, '/program');
    assert.equal(originalA.current.id, first.id);
    assert.equal((await get(b, '/program')).current.id, first.id);
    assert.equal((await get(excluded, '/program')).current, null);
    assert.equal(originalA.current.receipt.readAt, null);
    assert.equal(originalA.current.receipt.deliveredAt, null);
    const delivered = await value(narrative + '/inventory/' + first.id + '/receipt', b, {
        method: 'PUT', body: { state: 'delivered' },
    });
    assert.ok(delivered.deliveredAt);
    assert.equal(delivered.readAt, null);
    const bytes = path + '/assets/' + file.id + '/content';
    await value(bytes, a, { binary: true });
    await value(bytes, excluded, { status: 404 });
    assert.equal((await value(path + '/assets', excluded)).assets.length, 0);

    const chatPath = narrative + '/chat/' + a.id;
    const chatMessage = (actor, body) => value(chatPath, actor, {
        method: 'POST', body: command(actor, { characterId: a.characterId, body }),
    });
    const dmChat = [watch(dm, 'narrative.chat'), watch(codm, 'narrative.chat')];
    const privateMessage = await chatMessage(a, 'Domanda privata dei custodi.');
    await Promise.all(dmChat);
    assert.equal((await value(chatPath, codm)).items[0].id, privateMessage.id);
    const replyAuthors = new Set();
    for (const [sender, text] of [[dm, 'Cerca il custode.'], [codm, 'Porta con te il sigillo.']]) {
        const received = watch(a, 'narrative.chat');
        const reply = await chatMessage(sender, text);
        await received;
        const message = (await value(chatPath, a)).items.find(item => item.id === reply.id);
        assert.equal(message.authorId, sender.id);
        replyAuthors.add(message.authorName);
    }
    assert.equal(replyAuthors.size, 2);
    await value(chatPath, b, { status: 404 });

    const samples = [];
    let lastRollId;
    for (let index = 0; index < trials + warmup; index++) {
        const draft = await makeDraft(dm, 'Incontro al molo ' + index,
            'Quando la luna sarà alta, raggiungi il vecchio santuario.\n\nI custodi conoscono il segnale.');
        const publicationBody = await publicationCommand(draft, [a]);
        const publishViews = [watch(a, 'narrative.program'), watch(codm, 'narrative.program'), watch(dm, 'narrative.program')];
        const stamp = performance.now();
        const programCmd = postProgram(publicationBody);
        const arrived = await publishViews[0];
        const snapshots = await Promise.all([
            measure(() => get(a, '/program')), measure(() => get(a, '/notices')),
        ]);
        const posted = await programCmd;
        await Promise.all(publishViews);
        const [program, notices] = snapshots.map(({ result }) => result);
        assert.equal(program.current.id, posted.id);
        assert.equal(program.current.content.title, 'Incontro al molo ' + index);
        assert.equal(program.current.receipt.readAt, null);
        const notice = notices.items.find(item => item.kind === 'publication' && item.targetId === posted.id);
        assert.ok(notice, 'The authorized recipient sees the neutral delivery');
        assert.doesNotMatch(JSON.stringify(notice), /Incontro al molo|vecchio santuario/);
        assert.doesNotMatch(JSON.stringify(arrived.payload), /Incontro al molo|vecchio santuario|targetId/);

        const receiptViews = [watch(codm, 'narrative.program'), watch(dm, 'narrative.program'), watch(a, 'narrative.program')];
        const receiptStart = performance.now();
        const receiptCmd = value(narrative + '/inventory/' + posted.id + '/receipt', a, {
            method: 'PUT', body: { state: 'read' },
        });
        const gotReceipt = await receiptViews[0];
        const receiptProof = await measure(() => get(codm, '/publications/' + posted.id));
        await Promise.all([receiptCmd, ...receiptViews]);
        assert.ok(receiptProof.result.recipients[0].receipt.readAt);
        assert.ok(receiptProof.result.recipients[0].receipt.deliveredAt);

        const rollDeliveries = [watch(a, 'narrative.rolls'), watch(codm, 'narrative.rolls'), watch(dm, 'narrative.rolls')];
        const rollStart = performance.now();
        const rollCmd = ask('Figure al molo ' + index);
        const gotRoll = await rollDeliveries[0];
        assert.doesNotMatch(JSON.stringify(gotRoll.payload), /"(?:dc|publicDc|targetId|recipients)"/);
        const visibleRolls = await measure(() => get(a, '/rolls?pending=true'));
        const roll = await rollCmd;
        await Promise.all(rollDeliveries);
        assert.equal(visibleRolls.result.items.length, 1);
        assert.equal(visibleRolls.result.items[0].id, roll.id);
        assert.equal(visibleRolls.result.items[0].dc, undefined);
        assert.equal(visibleRolls.result.items[0].recipients[0].modifier, expectedPerception);
        const target = visibleRolls.result.items[0].recipients[0];

        const answerViews = [watch(codm, 'narrative.rolls'), watch(dm, 'narrative.rolls'), watch(a, 'narrative.rolls')];
        const answerStart = performance.now();
        const total = index % 2 === 0 ? 24 : -2;
        const answer = value(narrative + '/rolls/' + roll.id + '/' + a.characterId, a, {
            method: 'PUT', body: command(a, { action: 'answer', expectedRevision: target.revision, total }),
        });
        const gotAnswer = await answerViews[0];
        const verified = await measure(() => get(codm, '/rolls/' + roll.id));
        await Promise.all([answer, ...answerViews]);
        assert.equal(verified.result.dc, 19);
        assert.equal(verified.result.recipients[0].total, total, 'The server must preserve the physical total');
        assert.equal(verified.result.recipients[0].suggestedSuccess, total >= 19);
        const own = await get(a, '/rolls/' + roll.id);
        assert.equal(own.recipients[0].total, total);
        assert.equal(own.recipients[0].suggestedSuccess, undefined);
        lastRollId = roll.id;
        samples.push({
            publishSocketMs: arrived.at - stamp,
            publishVisibleMs: snapshots[0].finishedAt - stamp,
            noticeAvailableMs: snapshots[1].finishedAt - stamp,
            receiptSocketMs: gotReceipt.at - receiptStart,
            receiptVisibleMs: receiptProof.finishedAt - receiptStart,
            rollSocketMs: gotRoll.at - rollStart,
            rollVisibleMs: visibleRolls.finishedAt - rollStart,
            responseSocketMs: gotAnswer.at - answerStart,
            responseVisibleMs: verified.finishedAt - answerStart,
        });
    }

    assert.equal((await get(b, '/program')).current.id, first.id);
    assert.equal((await get(excluded, '/notices')).unread, 0);
    assert.equal((await get(excluded, '/inventory')).items.length, 0);
    assert.equal((await get(b, '/rolls?pending=true')).items.length, 0);
    assert.equal(excluded.connection.received.flatMap(invalidationKind).filter(kind => kind.startsWith('narrative.')).length, 0);
    await value(narrative + '/rolls/' + lastRollId, excluded, { status: 404 });

    const cursor = a.connection.lastCursor;
    a.connection.socket.disconnect();
    const offlineDraft = await makeDraft(dm, 'Messaggio a rete assente', 'L’onda ha cancellato le orme.');
    const offlineProgram = await postProgram(await publicationCommand(offlineDraft, [a], { mode: 'silent' }));
    const offlineRoll = await ask('Il rumore dell’onda', 'forced_dialog');
    const resumedStart = performance.now();
    const rejoined = await connect(a, cursor);
    const restored = await Promise.all([get(a, '/program'), get(a, '/rolls?pending=true'), get(a, '/notices')]);
    const reconnectMs = performance.now() - resumedStart;
    assert.equal(rejoined.sync.mode, 'replay');
    assert.ok(invalidationKind(rejoined).includes('narrative.program'));
    assert.ok(invalidationKind(rejoined).includes('narrative.rolls'));
    assert.equal(restored[0].current.id, offlineProgram.id);
    assert.deepEqual(restored[1].items.map(item => item.id), [offlineRoll.id]);
    assert.ok(restored[2].items.some(item => item.targetId === offlineRoll.id));
    assert.ok(!restored[2].items.some(item => item.targetId === lastRollId));

    const beforeRevocation = await get(dm, '/program');
    await value(narrative + '/program/' + first.id, dm, {
        method: 'PUT', body: command(dm, {
            expectedProgramRevision: beforeRevocation.programRevision, action: 'revoke',
            recipients: [{ accountId: a.id, characterId: a.characterId }],
        }),
    });
    await value(narrative + '/inventory/' + first.id, a, { status: 404 });
    assert.equal((await get(a, '/inventory?q=Dispaccio')).items.length, 0);
    await value(bytes, a, { status: 404 });
    await value(bytes, b, { binary: true });

    const pageRows = 144;
    const series = randomUUID();
    const libraryTitle = 'Annotazione lunga ' + series;
    const chatPrefix = 'Conversazione estesa ' + series;
    const narrativeText = 'Abbiamo attraversato il ponte di legno quando si è alzata la marea. '.repeat(24);
    for (let index = 0; index < pageRows; index++) {
        await makeDraft(dm, libraryTitle + ' ' + index, narrativeText);
        await chatMessage(a, `${chatPrefix} ${index}. ${narrativeText}`);
    }
    const paging = {
        library: await pageThrough(codm, '/library?limit=24&q=' + encodeURIComponent(libraryTitle), pageRows),
        chat: await pageThrough(a, '/chat/' + a.id + '?limit=24&q=' + encodeURIComponent(chatPrefix), pageRows),
    };

    const measurements = samples.slice(warmup);
    const metrics = Object.fromEntries(Object.keys(measurements[0]).map(field => [
        field, distribution(measurements.map(sample => sample[field])),
    ]));
    const report = {
        release: status.release, network: 'real Socket.IO WebSocket and HTTP over loopback',
        cpu: cpus()[0]?.model, kernel: release(), node: process.version,
        roles: { dungeonMasters: 2, addressedPlayers: 2, excludedPlayers: 1 },
        trials, warmup, metrics, samples: measurements, warmupSamples: samples.slice(0, warmup),
        reconnect: { timeMs: Math.round(reconnectMs * 10) / 10, replay: true, exactProgram: true, pendingOnly: true },
        paging,
        scope: { separatePrograms: true, privateAttachment: true, privateChat: true,
            coDmAuthorsDistinguished: true, revocationRemovesArchiveAndBytes: true,
            deliveryObservedBeforeRead: true,
            secretDcAbsentFromPlayerAndSocket: true, excludedSocketNarrativeEvents: 0 },
    };
    await writeFile(join(output, 'narrative-realtime.json'), JSON.stringify(report, null, 2) + '\n', { mode: 0o600 });
    console.log(JSON.stringify({ metrics, reconnect: report.reconnect, paging, scope: report.scope }, null, 2));
} finally {
    for (const timer of heartbeatTimers) clearInterval(timer);
    for (const socket of connections) socket.disconnect();
}
