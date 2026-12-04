import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

const stage = process.argv[2];
assert.ok(['baseline', 'candidate'].includes(stage), 'Usage: node checkpoint-pwa.mjs baseline|candidate');
const fixture = await readBaseline();
const output = join(evidence, stage + '-pwa');
await mkdir(output, { recursive: true });
const spki = process.env.GRIMORIA_QA_TLS_SPKI;
const browser = await playwright.chromium.launch({
  executablePath: process.env.GRIMORIA_QA_CHROMIUM,
  args: spki ? [`--ignore-certificate-errors-spki-list=${spki}`] : [],
});
const tabsName = 'Sezioni della scheda';
const portrait = fixture.illustration;
const hpPath = fixture.path + '/characters/' + fixture.sheets.transcribed.id + '/hp';

async function open(actor, serviceWorkers) {
  const context = await browser.newContext({
    baseURL: origin, viewport: { width: 820, height: 1180 }, hasTouch: true, isMobile: true,
    serviceWorkers,
  });
  const request = await signIn(context, fixture.actors[actor]);
  const page = await context.newPage();
  const frames = [];
  page.on('websocket', socket => {
    if (new URL(socket.url()).searchParams.get('transport') === 'websocket') {
      socket.on('framereceived', ({ payload }) => frames.push(payload));
    }
  });
  return { page, context, request, frames };
}

async function enter(page) {
  await page.goto('/');
  await page.getByRole('button', { name: fixture.campaignName, exact: false }).click();
}

try {
  const [player, director] = await Promise.all([open('transcribed', 'allow'), open('secondDm', 'block')]);
  await Promise.all([enter(player.page), enter(director.page)]);
  const tabs = player.page.getByRole('tablist', { name: tabsName, exact: true });
  await tabs.waitFor();
  await player.page.getByText(fixture.sheets.transcribed.name, { exact: true }).first().waitFor();
  await player.page.waitForFunction(() => !!navigator.serviceWorker.controller);
  assert.equal(await player.page.evaluate(() => isSecureContext), true);
  assert.equal(await director.page.evaluate(() => !!navigator.serviceWorker.controller), false);
  assert.notDeepEqual(await player.context.cookies(), await director.context.cookies());
  assert.equal((await player.context.request.get(portrait)).status(), 200);
  assert.equal((await director.request(hpPath)).value.hitPoints.current, fixture.sheets.transcribed.state.hitPoints.current);
  assert.ok(player.frames.length > 0 && director.frames.length > 0);
  await player.context.setOffline(true);
  await player.page.reload();
  await player.page.getByText('Dispositivo offline', { exact: true }).waitFor();
  assert.equal(await tabs.isVisible(), false);
  assert.equal(await player.page.getByText(fixture.sheets.transcribed.name, { exact: true }).count(), 0);
  const privateCacheEntries = await player.page.evaluate(async () => {
    const results = [];
    for (const name of await caches.keys()) {
      const cache = await caches.open(name);
      for (const request of await cache.keys()) {
        const path = new URL(request.url).pathname;
        if (path.startsWith('/api/')) results.push(path);
      }
    }
    return results;
  });
  assert.deepEqual(privateCacheEntries, []);
  await player.page.screenshot({ path: join(output, 'offline.png'), animations: 'disabled' });
  assert.equal((await director.request('/auth/me')).value.id, fixture.actors.secondDm.id);
  await player.context.setOffline(false);
  await enter(player.page);
  await tabs.waitFor();
  assert.deepEqual((await player.request(hpPath)).value.hitPoints, fixture.sheets.transcribed.state.hitPoints);
  await player.page.screenshot({ path: join(output, 'reconnect.png'), animations: 'disabled' });
  await writeFile(join(output, 'results.json'), JSON.stringify({
    browser: browser.version(), stage, serviceWorker: true, otherClientOnline: true,
    privateCacheEntries, offlineShell: true, reconnect: true, independentWebSocketTraffic: true,
  }, null, 2));
  console.log('PWA verificata con cache limitata al guscio, due sessioni WebSocket, disconnessione e rientro.');
} finally {
  await browser.close();
}
