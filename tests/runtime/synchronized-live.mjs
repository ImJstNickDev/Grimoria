import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { writeFile, mkdir } from 'node:fs/promises';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { origin, evidence, playwright, signIn, readBaseline } from './checkpoint-fixture.mjs';
import { password, api } from '../builder/support.mjs';

assert.equal(new URL(origin).hostname, '127.0.0.1');
const { actors, path, campaignName } = await readBaseline();
const folder = join(evidence, 'synchronized-live');
await mkdir(folder, { recursive: true });
const browser = await playwright.chromium.launch({
  executablePath: process.env.GRIMORIA_QA_CHROMIUM,
  args: [
    '--autoplay-policy=no-user-gesture-required',
    '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding',
  ],
});
const errors = [];
const profiles = [];
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const b = (p, name) => p.getByRole('button', { name, exact: true });
async function open(actor, viewport) {
  const ctx = await browser.newContext({ baseURL: origin, viewport });
  const auth = await signIn(ctx, actor),
    p = await ctx.newPage();
  p.on('pageerror', (e) => errors.push(String(e)));
  p.setDefaultTimeout(14000);
  await p.goto('/');
  await p.getByRole('button', { name: new RegExp(campaignName) }).click();
  await p.getByRole('navigation', { name: 'Navigazione campagna' }).waitFor();
  profiles.push(p);
  return { ctx, p, auth };
}
const json = async (actor, suffix, method = 'GET', body, status = 200) =>
  (await actor.auth(path + '/narrative' + suffix, { method, body, status })).value;
const result = { sameHost: [], media: 'H.264/AAC 1280×720, 25 fps, with visible timecode' };
const screenshot = (p, name) => p.screenshot({ path: join(folder, name + '.png') });
try {
  const [dm, a, beta] = await Promise.all([
    open(actors.dm, { width: 1440, height: 900 }),
    open(actors.transcribed, { width: 1280, height: 800 }),
    open(actors.guided, { width: 820, height: 1180 }),
  ]);
  const excluded = api(await browser.newContext({ baseURL: origin }));
  await excluded('/auth/login', { method: 'POST', body: { username: 'player-transcribe', password } });
  const p = dm.p;
  await b(p, 'RTDungeon').click();
  await b(p, 'Libreria').click();
  await p.getByText('Media della libreria', { exact: true }).click();
  const upload = p.locator('form.upload:visible');
  async function uploadFile(file, endpoint) {
    const assets = async () => (await dm.auth(path + '/assets')).value.assets;
    const existing = new Set((await assets()).map((asset) => asset.id));
    await upload.locator('input[type=file]:enabled').setInputFiles(file);
    const [response] = await Promise.all([
      p.waitForResponse((r) => r.url().endsWith(path + endpoint) && ['POST', 'PUT'].includes(r.request().method())),
      b(upload, 'Carica').click(),
    ]);
    assert.equal(response.status(), 201);
    const created = (await assets()).filter((a) => !existing.has(a.id) && a.name === basename(file));
    assert.equal(created.length, 1);
    return created[0];
  }
  const video = await uploadFile(process.env.GRIMORIA_QA_VIDEO ?? join(evidence, 'timecode.mp4'), '/assets/video');
  const img = await uploadFile(
    fileURLToPath(new URL('../../apps/web/src/assets/grimoria-atlas.webp', import.meta.url)),
    '/assets',
  );
  await p.getByText('Media della libreria', { exact: true }).click();
  await b(p, 'Diretta').click();
  const program = await json(dm, '/program');
  const recipients = [actors.transcribed, actors.guided].map((actor) => {
    const { accountId, characterId } = program.recipients.find((r) => r.accountId === actor.id);
    return { accountId, characterId };
  });
  // The migrated fixture contains a pending forced physical roll. Resolve it through the DM command.
  for (const roll of (await json(dm, '/rolls?pending=true')).items.filter(
    (r) => r.label === 'Il rumore dell’onda',
  )) {
    for (const recipient of roll.recipients.filter((r) => r.status === 'pending'))
      await json(dm, '/rolls/' + roll.id + '/' + recipient.characterId, 'PUT', {
        protocolVersion: 1,
        commandId: randomUUID(),
        expectedMembershipEpoch: program.membershipEpoch,
        expectedRevision: recipient.revision,
        action: 'cancel',
      });
  }
  const docTitle = 'Il santuario ' + randomUUID().slice(0, 8);
  const composer = p.getByRole('region', { name: 'Compositore della diretta' });
  await composer.getByRole('textbox', { name: 'Titolo', exact: true }).fill(docTitle);
  await composer.getByLabel('Tipo', { exact: true }).selectOption('sequence');
  const add = async (type) => {
    await composer.getByLabel('Nuovo segmento').selectOption(type);
    await b(p, '+ Segmento').click();
  };
  await add('image');
  await composer.getByLabel('Asset', { exact: true }).selectOption(img.id);
  await add('text');
  await composer.getByLabel('Testo narrativo').fill('La porta del santuario si apre.');
  await add('animation');
  await composer.getByLabel('Testo narrativo').fill('La luce attraversa il portale');
  await add('video');
  await composer.getByLabel('Asset', { exact: true }).selectOption(video.id);
  await b(p, 'Prima').click();
  await b(p, 'Prima').click();
  await b(p, 'Prima').click();
  await b(p, 'Duplica segmento').click();
  await b(p, 'Rimuovi').click();
  await b(p, 'Salva bozza').click();
  await p.getByText('Bozza salvata.', { exact: true }).waitFor();
  for (const [w, h] of [
    [1440, 900],
    [1920, 1080],
    [1280, 800],
    [820, 1180],
    [1180, 820],
    [360, 800],
    [320, 650],
  ]) {
    await p.setViewportSize({ width: w, height: h });
    assert.ok(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 2), 'Overflow ' + w);
    if (w === 1440 || w === 360) {
      await p.locator('.sequence-grid').scrollIntoViewIfNeeded();
      await screenshot(p, 'composer-' + w);
    }
  }
  await p.setViewportSize({ width: 1440, height: 900 });
  await b(p, 'Anteprima').click();
  await b(p, 'Riproduci').click();
  await p.waitForFunction(() => document.querySelector('.n-composer video')?.currentTime > 0.2);
  await screenshot(p, 'preview');
  await b(p, 'Modifica').click();
  assert.ok(!(await json(a, '/program')).current?.content.title.includes(docTitle));
  const checked = await json(dm, '/library?q=' + encodeURIComponent(docTitle));
  const doc = await json(dm, '/library/' + checked.items[0].id);
  const common = { expectedMembershipEpoch: program.membershipEpoch, protocolVersion: 1 };
  const started = performance.now();
  const published = await json(dm, '/program', 'POST', {
    ...common,
    commandId: randomUUID(),
    expectedProgramRevision: (await json(dm, '/program')).programRevision,
    documentId: doc.id,
    revision: doc.revision,
    source: 'draft',
    all: false,
    recipients,
    notice: { mode: 'normal', dismissible: true, deferrable: false, priority: 0 },
  });
  result.publishMs = performance.now() - started;
  const pub = published.id;
  const get = async () => (await json(a, '/program')).current;
  async function control(action, extra = {}) {
    const state = await json(dm, '/program');
    const instance = state.programs.find((i) => i.id === pub).playbacks[0];
    return json(dm, '/program/' + pub + '/playback/' + instance.id, 'PUT', {
      ...common,
      commandId: randomUUID(),
      expectedProgramRevision: state.programRevision,
      expectedPlaybackRevision: instance.revision,
      action,
      ...extra,
    });
  }
  assert.notEqual((await excluded(path + '/narrative/program')).value.current?.id, pub);
  const hidden = await excluded(path + '/narrative/inventory/' + pub, { status: 404 });
  assert.equal(hidden.status, 404);
  await Promise.all([a, beta].map((t) => b(t.p, 'Live').click()));
  const stage = (p) => p.locator('.n-live .sequence-stage video');
  for (const t of [a, beta]) await stage(t.p).waitFor();
  await Promise.all(
    [a, beta].map((t) => t.p.waitForFunction(() => document.querySelector('.n-live video')?.readyState >= 2)),
  );
  result.preparationMs = performance.now() - started - result.publishMs;
  // Install a frame callback on each actual video element. currentTime alone can advance before presentation.
  const collect = async (p) =>
    p.evaluate(() => {
      const v = document.querySelector('.n-live video');
      window.lastPresented = undefined;
      const frame = (_, m) => {
        window.lastPresented = { media: m.mediaTime, display: m.expectedDisplayTime, frames: m.presentedFrames };
        v.requestVideoFrameCallback(frame);
      };
      v.requestVideoFrameCallback(frame);
    });
  await Promise.all([a, beta].map((t) => collect(t.p)));
  const playAt = performance.now();
  const monitor = p
    .locator('.n-deliveries')
    .filter({ has: p.getByRole('heading', { name: docTitle, exact: true }) });
  await b(monitor, 'Avvia').click();
  await Promise.all([a, beta].map((t) => t.p.waitForFunction(() => window.lastPresented?.media > 0.05)));
  result.firstFramesMs = performance.now() - playAt;
  const timeline = (await get()).playbacks[0];
  const clockBefore = performance.now(),
    clock = await json(dm, '/clock'),
    clockAfter = performance.now();
  const serverOffset = clock.serverMs - (clockBefore + clockAfter) / 2;
  for (let i = 0; i < 200; i++) {
    const snapshot = await Promise.all(
      [a, beta].map((t) =>
        t.p.evaluate(() => ({
          frame: window.lastPresented.media * 1000,
          current: document.querySelector('.n-live video').currentTime * 1000,
        })),
      ),
    );
    const expected = timeline.positionMs + Math.max(0, performance.now() + serverOffset - timeline.anchorServerMs);
    result.sameHost.push({
      expected,
      players: snapshot,
      skew: Math.abs(snapshot[0].frame - snapshot[1].frame),
    });
    await wait(300);
  }
  await monitor.scrollIntoViewIfNeeded();
  await screenshot(p, 'monitor');
  await screenshot(a.p, 'live-video');
  await b(a.p, 'RTDungeon').click();
  assert.ok(await stage(a.p).evaluate((v) => v.currentTime > 25));
  await control('pause');
  await a.p.waitForFunction(() => document.querySelector('.n-live video')?.paused);
  await control('seek', { positionMs: video.durationMs + 1500 });
  await a.p.locator('.n-live img').waitFor();
  await control('seek', { positionMs: 40000 });
  await control('play');
  await beta.ctx.setOffline(true);
  await wait(1500);
  await beta.ctx.setOffline(false);
  await beta.p.waitForFunction(() => document.querySelector('.n-live video')?.currentTime > 41);
  await control('end');
  await a.p.getByText('In attesa della diretta', { exact: true }).waitFor();
  await b(p, 'Libreria').click();
  await p.getByText('Media della libreria', { exact: true }).click();
  await p.evaluate(() => window.grimoriaAppearance.setTheme('light'));
  await p.locator('.asset-filters').scrollIntoViewIfNeeded();
  await screenshot(p, 'library');
  await p.getByText('Media della libreria', { exact: true }).click();
  await p.locator('.n-index button').filter({ hasText: docTitle }).first().click();
  await b(p, 'Duplica').click();
  await composer.getByRole('textbox', { name: 'Titolo', exact: true }).fill(docTitle + ' (seconda versione)');
  await b(p, 'Salva bozza').click();
  await p.getByText('Bozza salvata.', { exact: true }).waitFor();
  assert.equal((await json(dm, '/library?q=' + encodeURIComponent(docTitle))).items.length, 2);
  assert.deepEqual(errors, []);
  const pct = (v, q) => [...v].sort((a, b) => a - b)[Math.ceil(q * v.length) - 1];
  result.frameSkew = {
    p50: pct(
      result.sameHost.map((x) => x.skew),
      0.5,
    ),
    p95: pct(
      result.sameHost.map((x) => x.skew),
      0.95,
    ),
    max: Math.max(...result.sameHost.map((x) => x.skew)),
  };
  result.absoluteErrorP95 = pct(
    result.sameHost.flatMap((x) => x.players.map((p) => Math.abs(p.frame - x.expected))),
    0.95,
  );
  assert.ok(result.frameSkew.p95 < 250 && result.absoluteErrorP95 < 350, 'Frame alignment outside tolerance');
  await writeFile(join(folder, 'measurements.json'), JSON.stringify(result, null, 2));
  console.log({
    publishMs: result.publishMs,
    preparationMs: result.preparationMs,
    firstFramesMs: result.firstFramesMs,
    frameSkew: result.frameSkew,
    absoluteErrorP95: result.absoluteErrorP95,
  });
} catch (e) {
  for (const [i, p] of profiles.entries()) await screenshot(p, 'failure-' + i).catch(() => {});
  console.error(errors);
  throw e;
} finally {
  await browser.close();
}
