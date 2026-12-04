import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { cpus, release, totalmem } from 'node:os';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import {
  activateDraft, campaignName, content, createDraft, provision, saveDraft, woundedState,
} from '../builder/support.mjs';
import { distribution } from '../builder/performance-report.mjs';

const origin = new URL(process.env.GRIMORIA_PUBLIC_ORIGIN);
assert.ok(['127.0.0.1', '192.168.77.1'].includes(origin.hostname), 'Use a fresh isolated fixture');
const output = process.env.GRIMORIA_QA_OUT;
assert.ok(output, 'Set GRIMORIA_QA_OUT to the local evidence directory');
const trials = Number(process.env.GRIMORIA_QA_PERFORMANCE_TRIALS ?? 30);
const warmup = Number(process.env.GRIMORIA_QA_PERFORMANCE_WARMUP ?? 2);
const slots = process.argv[2] === 'slot';
assert.ok(process.argv.length === 2 || slots, 'Usage: node realtime-timing.mjs [slot]');
assert.ok(Number.isInteger(trials) && trials > 0 && Number.isInteger(warmup) && warmup >= 0);
const { chromium } = process.env.GRIMORIA_PLAYWRIGHT
  ? await import(pathToFileURL(process.env.GRIMORIA_PLAYWRIGHT))
  : await import('../builder/node_modules/playwright-core/index.mjs');

const tablet = { width: 820, height: 1180 };
const desktop = { width: 1440, height: 900 };
const characterName = 'Edda del Porto';
const button = (parent, name) => parent.getByRole('button', { name, exact: true });

function installTimingProbe() {
  let active;
  const now = () => performance.timeOrigin + performance.now();
  const originalFetch = window.fetch;
  const originalJson = Response.prototype.json;
  const projected = new WeakMap();
  Response.prototype.json = function (...args) {
    const body = originalJson.apply(this, args);
    const reading = projected.get(this);
    if (!reading) return body;
    return body.then(value => {
      reading.revision = value.revision;
      reading.end = now();
      return value;
    });
  };
  window.fetch = function (input, init) {
    const probe = active;
    const url = new URL(input instanceof Request ? input.url : input, location.href);
    const method = init?.method ?? (input instanceof Request ? input.method : 'GET');
    if (probe && method === 'POST' && url.pathname === probe.commandPath && probe.click != null) {
      probe.commandSent = now();
    }
    const pending = originalFetch.call(this, input, init);
    if (probe && method === 'GET' && probe.projectionPaths.includes(url.pathname)) {
      const reading = { path: url.pathname, start: now() };
      probe.reads.push(reading);
      // Observe the application's own JSON decode before the UI receives it.
      return pending.then(response => {
        if (response.ok) projected.set(response, reading);
        return response;
      });
    }
    return pending;
  };

  const NativeWebSocket = window.WebSocket;
  window.WebSocket = class extends NativeWebSocket {
    constructor(...args) {
      super(...args);
      this.addEventListener('message', ({ data }) => {
        const probe = active;
        if (!probe || typeof data !== 'string' || !data.startsWith('42["sync",')) return;
        const received = now();
        const [, envelope] = JSON.parse(data.slice(2));
        for (const event of envelope.sync.events) {
          if (event.kind === 'character.sheet_changed') probe.socket.push({ cursor: event.cursor, received });
        }
      });
    }
  };

  const recent = new Set();
  window.grimoriaRuntimeTiming = (phase, cursor) => {
    if (phase !== 'invalidation') return;
    recent.add(cursor);
    if (recent.size > 64) recent.delete(recent.values().next().value);
    if (active) active.invalidations.push({ cursor, at: now() });
  };

  window.grimoriaRuntimeProbe = {
    accepted(cursor) { return recent.has(cursor); },
    begin({ commandPath, expected, slotLevel }, target) {
      const probe = {
        commandPath, projectionPaths: [commandPath, commandPath.replace(/\/(hp|runtime)$/, '/sheet')],
        click: target ? null : now(), socket: [], invalidations: [], reads: [], visibleAt: null,
      };
      active = probe;
      performance.clearResourceTimings();
      const selector = slotLevel
        ? `button[aria-label^="Gestisci Livello ${slotLevel}, ${expected} di"]`
        : '.hit-points-number, button[aria-label^="Punti ferita. "] strong';
      const matches = () => [...document.querySelectorAll(selector)].some(element =>
        element.getClientRects().length > 0 && (slotLevel || Number.parseInt(element.textContent, 10) === expected));
      if (matches()) throw new Error('Il risultato da misurare è già visibile');
      function paint() {
        if (active !== probe) return;
        if (matches()) probe.visibleAt = now();
        else requestAnimationFrame(paint);
      }
      if (!target) {
        requestAnimationFrame(paint);
      } else {
        target.addEventListener('click', () => {
          probe.click = now();
          requestAnimationFrame(paint);
        }, { capture: true, once: true });
      }
    },
    result() {
      if (!active?.visibleAt) return null;
      const response = performance.getEntriesByName(location.origin + active.commandPath)
        .find(entry => entry.initiatorType === 'fetch'
          && Number.isFinite(active.commandSent)
          && performance.timeOrigin + entry.startTime >= active.commandSent - 0.1);
      return {
        ...active,
        commandResponse: response ? performance.timeOrigin + response.responseEnd : null,
      };
    },
  };
}

async function launch() {
  const spki = process.env.GRIMORIA_QA_TLS_SPKI;
  const executablePath = process.env.GRIMORIA_QA_CHROMIUM;
  return chromium.launch({
    ...(executablePath ? { executablePath } : {}),
    args: spki ? [`--ignore-certificate-errors-spki-list=${spki}`] : [],
  });
}

async function openSheet(browser, actor, viewport, isDm) {
  const context = await browser.newContext({
    baseURL: origin.href, storageState: await actor.context.storageState(), serviceWorkers: 'block',
    viewport, hasTouch: !isDm, isMobile: !isDm, locale: 'it-IT',
  });
  const page = await context.newPage();
  page.setDefaultTimeout(10_000);
  await page.addInitScript(installTimingProbe);
  await page.goto('/');
  await page.getByRole('button', { name: new RegExp(campaignName, 'u') }).click();
  const navigation = page.getByRole('navigation', { name: 'Navigazione campagna' });
  await button(navigation, isDm ? 'Personaggi' : 'Scheda').click();
  if (isDm) await button(page, `Apri scheda di ${characterName}`).click();
  await page.getByRole('tab', { name: 'Generale', exact: true }).waitFor();
  if (slots) await page.getByRole('tab', { name: 'Magia', exact: true }).click();
  return { context, page };
}

function valueOn(page, current) {
  if (slots) {
    return page.getByRole('button', { name: new RegExp(`^Gestisci Livello II, ${current} di`, 'u') });
  }
  const text = new RegExp(`^${current}\\s*/\\s*52$`, 'u');
  const label = new RegExp(`^Punti ferita\\. ${current} su 52`, 'u');
  return page.locator('.hit-points-number').filter({ hasText: text })
    .or(page.getByRole('button', { name: label })).first();
}

async function probeResult(page) {
  const value = await page.waitForFunction(() => window.grimoriaRuntimeProbe.result());
  try {
    return await value.jsonValue();
  } finally {
    await value.dispose();
  }
}

function readServerPhases(raw) {
  const phases = new Map();
  for (const line of raw.split('\n')) {
    if (!line.startsWith('runtime_timing ')) continue;
    const [, phase, micros, key, revision] = line.split(' ');
    const record = phases.get(key) ?? {};
    assert.match(key, /^[a-f\d-]{36}$/u);
    record[phase] = Number(micros) / 1000;
    if (revision !== '-') record.revision = Number(revision);
    phases.set(key, record);
  }
  return phases;
}

function splitSample(sample, server) {
  if (!server.size) return sample;
  const command = server.get(sample.commandId);
  const event = server.get(sample.cursor);
  assert.equal(command?.revision, sample.revision);
  assert.ok(event?.outbox_appended >= command.outbox_started && event.outbox_appended <= command.commit_started);
  return {
    ...sample,
    commandReceiveMs: command.received - sample.commandSent,
    commandExecuteMs: command.outbox_started - command.received,
    outboxAppendMs: command.commit_started - command.outbox_started,
    commitMs: command.committed - command.commit_started,
    commitToDeliveryMs: event.delivery_started - command.committed,
    deliveryAuthorizationMs: event.sync_started - event.delivery_started,
    outboxReadMs: event.sync_finished - event.sync_started,
    emitAuthorizationMs: event.socket_emit - event.sync_finished,
    socketTransportMs: sample.socketReceived - event.socket_emit,
  };
}

const browser = await launch();
try {
  const { dm, player, path, ref } = await provision(browser, { published: true });
  const state = woundedState(ref);
  const draft = await createDraft(player, path, { mode: 'transcription' });
  const ready = await saveDraft(player, path, draft, {
    name: characterName, targetLevel: state.level, transcription: state,
    build: { ...draft.build, classes: Array(state.level).fill(ref(content.lamplighter)) },
  });
  const { value: character } = await activateDraft(player, path, ready);
  const commandPath = `${path}/characters/${character.id}/${slots ? 'runtime' : 'hp'}`;
  const apiPath = '/api/v1' + commandPath;
  const initialValue = slots ? 1 : 31;
  const measuredValue = slots ? 0 : 30;
  const reconnectValue = slots ? 1 : 29;
  const measurement = expected => ({ commandPath: apiPath, expected, slotLevel: slots ? 'II' : null });
  const { value: session } = await dm.request(path + '/sessions', { method: 'POST', body: {} });
  const slot = slots ? (await player.request(commandPath)).value.resources.find(
    resource => resource.kind === 'spellSlot' && resource.slotLevel === 2,
  ) : null;
  if (slots) assert.equal(slot?.current, initialValue);
  const expectedOperation = slots
    ? { kind: 'spendResource', resourceId: slot.id, amount: 1 }
    : { kind: 'setCurrent', current: measuredValue };
  const [writer, peer] = await Promise.all([
    openSheet(browser, player, tablet, false), openSheet(browser, dm, desktop, true),
  ]);
  const errors = [];
  for (const { page } of [writer, peer]) page.on('pageerror', error => errors.push(error.message));
  await Promise.all([writer, peer].map(async ({ page }, index) => {
    try {
      await valueOn(page, initialValue).waitFor();
    } catch (error) {
      const file = 'view-' + index;
      await page.screenshot({ path: join(output, file + '.png') });
      await writeFile(join(output, file + '.txt'),
        await page.locator('body').ariaSnapshot(), { mode: 0o600 });
      throw error;
    }
  }));

  async function reset(current) {
    const { value: view } = await dm.request(commandPath);
    const operation = slots ? { kind: 'recoverResource', resourceId: slot.id, amount: 1 } : { kind: 'setCurrent', current };
    return dm.request(commandPath, { method: 'POST', body: {
      protocolVersion: 1, commandId: randomUUID(), expectedRevision: view.revision,
      expectedSessionId: session.id, expectedMembershipEpoch: view.membershipEpoch,
      operation,
    } });
  }

  async function gesture() {
    if (slots) {
      await valueOn(writer.page, initialValue).tap();
      return button(writer.page.getByRole('dialog'), 'Usa uno slot').and(writer.page.locator(':enabled'));
    }
    const correction = writer.page.getByRole('slider', { name: 'Correzione PF correnti', exact: true });
    if (await correction.count() > 0) {
      await writer.page.waitForFunction(() =>
        document.querySelector('[aria-label="Correzione PF correnti"]:enabled'));
      await correction.evaluate((slider, current) => {
        slider.value = String(current);
        slider.dispatchEvent(new Event('input', { bubbles: true }));
      }, measuredValue);
      return writer.page.getByRole('button', { name: 'Correggi', exact: true }).and(writer.page.locator(':enabled'));
    }
    await writer.page.getByRole('button', { name: /^Punti ferita\. 31 su 52/u }).tap();
    const ordinary = writer.page.getByRole('dialog', { name: 'Punti ferita', exact: true });
    const dialog = writer.page.getByRole('dialog', { name: 'Correzioni dei punti ferita', exact: true });
    await ordinary.or(dialog).waitFor();
    if (await ordinary.isVisible()) await button(ordinary, 'Correzioni').tap();
    await dialog.waitFor();
    const kind = dialog.getByLabel('Operazione', { exact: true });
    if (await kind.isVisible()) await kind.selectOption('setCurrent');
    const direct = dialog.getByRole('slider', { name: 'Correzione PF correnti', exact: true });
    await direct.press('ArrowLeft');
    const preview = button(dialog, 'Calcola anteprima');
    if (await preview.isVisible()) await preview.tap();
    return button(dialog, 'Applica').and(dialog.locator(':enabled'));
  }

  let combatProjectionReads = 0;
  const countCombat = request => {
    if (new URL(request.url()).pathname === '/api/v1' + path + '/combat') combatProjectionReads++;
  };
  for (const {page} of [writer, peer]) page.on('request', countCombat);
  const samples = [];
  for (let index = 0; index < warmup + trials; index++) {
    if (index > 0) {
      await reset(initialValue);
      await Promise.all([[dm, peer], [player, writer]].map(async ([actor, client]) => {
        const { value: checkpoint } = await actor.request(path + '/sync');
        await client.page.waitForFunction(cursor =>
          window.grimoriaRuntimeProbe.accepted(cursor), checkpoint.sync.cursor,
        );
      }));
    }
    await Promise.all([writer, peer].map(({ page }) => valueOn(page, initialValue).waitFor()));
    // Distribute writes over the one-second polling interval.
    await pause((index * 373) % 1000);
    const target = await gesture();
    await target.waitFor({ state: 'visible' });
    await peer.page.evaluate(options => window.grimoriaRuntimeProbe.begin(options), measurement(measuredValue));
    await target.evaluate((element, options) => window.grimoriaRuntimeProbe.begin(options, element), measurement(measuredValue));
    const [response, local, remote] = await Promise.all([
      writer.page.waitForResponse(item => item.request().method() === 'POST' && new URL(item.url()).pathname === apiPath),
      probeResult(writer.page), probeResult(peer.page), target.press('Enter'),
    ]);
    assert.equal(response.status(), 200);
    assert.deepEqual(response.request().postDataJSON().operation, expectedOperation);
    const result = await response.json();
    const { value: committed } = await dm.request(commandPath);
    assert.equal(committed.revision, result.revision);
    assert.equal(slots
      ? committed.resources.find(resource => resource.id === slot.id).current
      : result.resolution.after.current, measuredValue);
    if (slots) {
      const close = button(writer.page.getByRole('dialog'), 'Chiudi');
      if (await close.isVisible()) await close.tap();
    }
    assert.equal(remote.socket.length, 1, 'Expected one relevant WebSocket event after setup settled');
    const event = remote.socket[0];
    const invalidation = remote.invalidations.find(item => item.cursor === event.cursor);
    assert.ok(invalidation, 'Expected one invalidation for the delivered cursor');
    assert.equal(remote.invalidations.length, 1);
    const projection = remote.reads.filter(read => read.revision === result.revision && read.end <= remote.visibleAt)
      .sort((left, right) => left.end - right.end)[0];
    assert.ok(projection, 'The peer read the exact revision observed on screen');
    assert.ok(local.commandSent && local.commandResponse);
    samples.push({
      commandId: result.commandId, revision: result.revision, cursor: event.cursor,
      commandSent: local.commandSent, socketReceived: event.received,
      userDispatchMs: local.commandSent - local.click,
      responseMs: local.commandResponse - local.click,
      localRenderMs: local.visibleAt - local.commandResponse,
      localMs: local.visibleAt - local.click,
      peerMs: remote.visibleAt - local.click,
      invalidationMs: invalidation.at - event.received,
      projectionDispatchMs: projection.start - invalidation.at,
      projectionHttpMs: projection.end - projection.start,
      peerRenderMs: remote.visibleAt - projection.end,
    });
  }

  for (const {page} of [writer, peer]) page.off('request', countCombat);
  await peer.context.setOffline(true);
  await peer.page.waitForFunction(() => !navigator.onLine);
  await valueOn(peer.page, measuredValue).waitFor({ state: 'hidden' });
  const { value: changedOffline } = await reset(reconnectValue);
  assert.equal(await valueOn(peer.page, reconnectValue).count(), 0);
  await peer.page.evaluate(options => window.grimoriaRuntimeProbe.begin(options), measurement(reconnectValue));
  await peer.context.setOffline(false);
  let reopenedMagic = false;
  if (slots) {
    const magic = peer.page.getByRole('tab', { name: 'Magia', exact: true });
    await magic.waitFor();
    if (await magic.getAttribute('aria-selected') !== 'true') {
      reopenedMagic = true;
      await magic.click();
    }
  }
  const resumed = await probeResult(peer.page);
  assert.ok(resumed.reads.some(read => read.revision === changedOffline.revision));
  assert.deepEqual(errors, []);

  const phases = readServerPhases(await readFile(join(output, 'server.log'), 'utf8'));
  const allSamples = samples.map(sample => splitSample(sample, phases));
  const measured = allSamples.slice(warmup);
  const fields = Object.keys(measured[0]).filter(key => key.endsWith('Ms'));
  const metrics = Object.fromEntries(fields.map(key => [key, distribution(measured.map(sample => sample[key]))]));
  const report = {
    label: process.env.GRIMORIA_QA_PERFORMANCE_LABEL,
    revision: process.env.GRIMORIA_QA_PERFORMANCE_REVISION,
    browser: browser.version(),
    postgres: process.env.GRIMORIA_QA_POSTGRES_VERSION,
    network: origin.protocol === 'https:' ? 'LAN isolata HTTPS/WSS' : 'loopback HTTP/WS',
    viewports: { tablet, desktop },
    host: { kernel: release(), cpu: cpus()[0]?.model, logicalCpus: cpus().length, ramBytes: totalmem() },
    operation: expectedOperation.kind, combatProjectionReads,
    trials, warmup, metrics, samples: measured, warmupSamples: allSamples.slice(0, warmup),
    reconnect: {
      verifiedRevision: changedOffline.revision, reopenedMagic,
      onlineToRenderMs: resumed.visibleAt - resumed.click,
    },
  };
  await writeFile(join(output, 'report.json'), JSON.stringify(report, null, 2) + '\n', { mode: 0o600 });
  console.log(JSON.stringify({ metrics, reconnect: report.reconnect }));
} finally {
  await browser.close();
}
