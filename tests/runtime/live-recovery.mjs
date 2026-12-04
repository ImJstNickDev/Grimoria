import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { origin, evidence, playwright, signIn, readBaseline } from './checkpoint-fixture.mjs';

assert.equal(new URL(origin).hostname, '127.0.0.1');
const { actors, path, campaignName } = await readBaseline();
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const folder = join(evidence, 'synchronized-live');
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const b = (p, name) => p.getByRole('button', { name, exact: true });
async function until(fn, ms = 20000) {
  const end = performance.now() + ms;
  while (performance.now() < end) {
    const v = await fn();
    if (v) return v;
    await sleep(125);
  }
  throw Error('Timeout: ' + fn);
}
try {
  const dc = await browser.newContext({ baseURL: origin }),
    pc = await browser.newContext({ baseURL: origin, viewport: { width: 1280, height: 800 } });
  const dm = await signIn(dc, actors.dm),
    player = await signIn(pc, actors.transcribed);
  const api = async (s, method = 'GET', body) => (await dm(path + '/narrative' + s, { method, body })).value;
  const program = await api('/program');
  const cmd = () => ({
    protocolVersion: 1,
    commandId: randomUUID(),
    expectedMembershipEpoch: program.membershipEpoch,
  });
  const { accountId, characterId } = program.recipients.find((r) => r.accountId === actors.transcribed.id);
  const peerTarget = program.recipients.find((r) => r.accountId === actors.guided.id);
  const recipients = [
    { accountId, characterId },
    { accountId: peerTarget.accountId, characterId: peerTarget.characterId },
  ];
  const doc = (await api('/library?q=Il+santuario&kind=sequence')).items[0];
  assert.ok(doc, 'Run synchronized-live.mjs first');
  const active = async () => (await player(path + '/narrative/program')).value.current;
  async function publish(mode = 'cinematic') {
    return api('/program', 'POST', {
      ...cmd(),
      expectedProgramRevision: (await api('/program')).programRevision,
      documentId: doc.id,
      revision: doc.revision,
      source: 'draft',
      all: false,
      recipients,
      notice: { mode, dismissible: mode === 'normal', deferrable: false, priority: 0 },
    });
  }
  async function control(action, extra = {}) {
    const p = await active(),
      state = p.playbacks[0];
    return api('/program/' + p.id + '/playback/' + state.id, 'PUT', {
      ...cmd(),
      expectedProgramRevision: (await api('/program')).programRevision,
      expectedPlaybackRevision: state.revision,
      action,
      ...extra,
    });
  }
  async function devices() {
    const p = await active();
    return api('/program/' + p.id + '/playback/' + p.playbacks[0].id + '/devices');
  }
  const previous = await active();
  if (previous?.notice.mode === 'cinematic') await control('end');
  for (const roll of (await api('/rolls?pending=true')).items.filter((r) => r.label === 'Il sigillo · cinema')) {
    for (const to of roll.recipients.filter((r) => r.status === 'pending'))
      await api('/rolls/' + roll.id + '/' + to.characterId, 'PUT', {
        ...cmd(),
        expectedRevision: to.revision,
        action: 'cancel',
      });
  }
  const lateContext = await browser.newContext({ baseURL: origin });
  await signIn(lateContext, actors.guided);
  const late = await lateContext.newPage();
  await late.goto('/');
  await late.getByRole('button', { name: new RegExp(campaignName) }).click();
  await late.getByRole('navigation', { name: 'Navigazione campagna' }).waitFor();
  await lateContext.setOffline(true);
  const p = await pc.newPage();
  p.setDefaultTimeout(20000);
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  // Simulate the policy decision only. After the gesture use the real browser media pipeline.
  await p.addInitScript(() => {
    const real = HTMLMediaElement.prototype.play;
    let allowed = false;
    document.addEventListener(
      'click',
      (e) => {
        if (e.target.closest('.sequence-unlock')) allowed = true;
      },
      true,
    );
    HTMLMediaElement.prototype.play = function () {
      if (!allowed && !this.muted) return Promise.reject(new DOMException('Gesture required', 'NotAllowedError'));
      return real.call(this);
    };
  });
  await p.goto('/');
  await p.getByRole('button', { name: new RegExp(campaignName) }).click();
  await p.getByRole('tab', { name: 'Magia' }).click();
  await p.getByRole('button', { name: /Effetti attivi/ }).click();
  await p.locator('.effects-drawer[open]').waitFor();
  const before = await p.evaluate(() => scrollY);
  await publish();
  const modal = p.getByRole('dialog', { name: 'Live' });
  await modal.waitFor();
  assert.equal(await p.locator('.effects-drawer[open]').count(), 0);
  await control('play');
  const tap = modal.getByRole('button', { name: /Tocca per avviare/ });
  await tap.waitFor();
  await until(async () => (await devices()).some((d) => d.status === 'audio_blocked'));
  await p.screenshot({ path: join(folder, 'autoplay.png') });
  await sleep(2200);
  await tap.click();
  const v = modal.locator('.sequence-stage video');
  await until(async () => await v.evaluate((n) => !n.paused && n.currentTime > 2));
  await until(async () => (await devices()).some((d) => d.status === 'playing'));
  await lateContext.setOffline(false);
  await late.getByRole('dialog', { name: 'Live' }).waitFor();
  await until(
    async () =>
      await late.locator('.n-dialog .sequence-stage video').evaluate((n) => !n.paused && n.currentTime > 2),
  );
  await lateContext.close();
  const cd = await pc.newCDPSession(p);
  const net = (latency, rate) =>
    cd.send('Network.emulateNetworkConditions', {
      offline: false,
      latency,
      downloadThroughput: rate,
      uploadThroughput: 1000000,
    });
  await cd.send('Network.enable');
  await net(160, 90000);
  await control('seek', { positionMs: 70000 });
  const buffering = await until(async () => (await devices()).find((d) => d.status === 'buffering'), 12000);
  await p.screenshot({ path: join(folder, 'buffering.png') });
  const recovering = performance.now();
  await net(35, 4000000);
  const postRecoveryFrame = await v.evaluate(
    (video) => new Promise((resolve) => video.requestVideoFrameCallback((_, frame) => resolve(frame.mediaTime))),
  );
  assert.ok(postRecoveryFrame >= 70);
  const sample = async () => {
    const s = (await active()).playbacks[0],
      t = (await api('/clock')).serverMs;
    const pos = await v.evaluate((e) => e.currentTime * 1000);
    return { pos, delta: pos - (s.positionMs + Math.max(0, t - s.anchorServerMs)) };
  };
  await until(async () => Math.abs((await sample()).delta) < 350);
  const recoveryMs = performance.now() - recovering;
  const drift = [];
  for (const lag of [35, 160, 50, 210, 65, 125, 30, 190]) {
    await net(lag, 4000000);
    await sleep(500);
    drift.push({ latencyMs: lag, ...(await sample()) });
  }
  await net(0, -1);
  await api('/rolls', 'POST', {
    ...cmd(),
    recipients: [characterId],
    kind: 'skill',
    stat: 'skill.perception',
    label: 'Il sigillo · cinema',
    instructions: 'Lancia il dado.',
    mode: 'normal',
    dc: 12,
    publicDc: false,
    deadline: null,
    adjustment: 0,
    notice: { mode: 'forced_dialog', priority: 100, dismissible: false, deferrable: false },
  });
  await p.keyboard.press('Escape');
  await modal.waitFor();
  assert.equal(await p.getByRole('heading', { name: 'Il sigillo · cinema' }).count(), 0);
  const replacement = await publish();
  assert.equal((await active()).id, replacement.id);
  await control('play');
  await modal.locator('video').first().waitFor();
  await p.screenshot({ path: join(folder, 'cinematic.png') });
  const view = await active();
  const segments = view.content.sequence.segments;
  const last = segments.at(-1),
    start = segments.slice(0, -1).reduce((sum, s) => sum + s.durationMs, 0);
  assert.equal(last.type, 'animation');
  await control('seek', { positionMs: start + 1000 });
  await modal.locator('[data-segment="' + last.id + '"]').waitFor();
  await pc.setOffline(true);
  await control('pause');
  await control('seek', { positionMs: start + 3000 });
  await pc.setOffline(false);
  const caption = modal.locator('[data-segment="' + last.id + '"] p');
  await until(
    async () =>
      (await caption.textContent({ timeout: 8000 })) ===
      Array.from(last.text)
        .slice(0, Math.ceil((Array.from(last.text).length * 3000) / last.durationMs))
        .join(''),
  );
  await p.emulateMedia({ reducedMotion: 'reduce' });
  await until(async () => (await caption.textContent()) === last.text);
  await control('end');
  const roll = p.getByRole('dialog', { name: 'Richiesta di tiro' });
  await roll.waitFor();
  await b(roll, 'Inserisci totale').click();
  await b(roll, '9').click();
  await b(roll, 'Invia totale').click();
  await roll.waitFor({ state: 'detached' });
  assert.equal(await p.getByRole('tab', { name: 'Magia', selected: true }).count(), 1);
  await until(async () => Math.abs((await p.evaluate(() => scrollY)) - before) < 8);
  const ordinary = await publish('normal');
  await p.getByRole('button', { name: /Contenuto narrativo · Apri/ }).click();
  const manual = p.getByRole('dialog', { name: 'Contenuto narrativo' });
  await manual.waitFor();
  await publish();
  await modal.waitFor();
  await api('/program/' + ordinary.id, 'PUT', {
    ...cmd(),
    expectedProgramRevision: (await api('/program')).programRevision,
    action: 'revoke',
    recipients,
  });
  await control('end');
  await modal.waitFor({ state: 'detached' });
  await p.getByRole('tab', { name: 'Magia', selected: true }).click({ timeout: 3500 });
  assert.equal(await manual.count(), 0, 'Un avviso revocato durante il cinema non può riaprire il dialogo');
  assert.deepEqual(errors, []);
  await writeFile(
    join(folder, 'recovery.json'),
    JSON.stringify({ buffering, recoveryMs, drift, restoredScroll: before }, null, 2),
  );
  console.log({ buffering: buffering.status, recoveryMs, drift, restoredScroll: before });
} finally {
  await browser.close();
}
