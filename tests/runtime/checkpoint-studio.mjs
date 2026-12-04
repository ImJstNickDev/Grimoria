import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createWriteStream } from 'node:fs';
import { mkdtemp, mkdir, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { password } from '../builder/support.mjs';
import { evidence, origin, playwright, readBaseline } from './checkpoint-fixture.mjs';

const [platform, app, stage] = process.argv.slice(2);
assert.ok(['linux', 'wine'].includes(platform) && app && ['baseline', 'candidate'].includes(stage),
  'Usage: node checkpoint-studio.mjs linux|wine executable baseline|candidate');
const fixture = await readBaseline();
const output = join(evidence, stage + '-studio-' + platform);
await mkdir(output, { recursive: true });

const probe = createServer();
await new Promise(resolve => probe.listen(0, '127.0.0.1', resolve));
const port = probe.address().port;
await new Promise(resolve => probe.close(resolve));

const profile = await mkdtemp(join(output, 'profile-'));
await writeFile(join(profile, 'server-url'), origin + '/\n', { mode: 0o600 });
const launcher = platform === 'wine' ? 'wine' : app;
const data = platform === 'wine' ? 'Z:' + profile.replaceAll('/', '\\') : profile;
const flags = [
  ...(platform === 'wine' ? [app, '--no-sandbox'] : ['--ozone-platform=x11']),
  `--remote-debugging-port=${port}`, `--user-data-dir=${data}`,
];
const log = createWriteStream(join(output, 'studio.log'));
const studio = spawn(launcher, flags, {
  env: { ...process.env, ...(platform === 'linux' ? { APPIMAGE_EXTRACT_AND_RUN: '1' } : {}) },
  detached: true,
});
studio.stdout.pipe(log);
studio.stderr.pipe(log);
const studioExit = new Promise((resolve, reject) => {
  studio.once('exit', resolve);
  studio.once('error', reject);
});

let inspector;
try {
  const debuggerUrl = `http://127.0.0.1:${port}`;
  for (let attempt = 0; attempt < 300; attempt++) {
    assert.equal(studio.exitCode, null, `Studio exited early: ${studio.exitCode}`);
    try {
      const targets = await fetch(debuggerUrl + '/json/list').then(response => response.json());
      if (targets.some(target => target.url.startsWith(origin))) break;
    } catch { /* The debugger starts after Electron. */ }
    await sleep(100);
  }
  inspector = await playwright.chromium.connectOverCDP(debuggerUrl, { timeout: 5000 });
  const page = inspector.contexts().flatMap(context => context.pages()).find(item => item.url().startsWith(origin));
  assert.ok(page, 'Studio should open the configured instance');
  page.setDefaultTimeout(10_000);
  await page.getByLabel('Nome utente', { exact: true }).fill(fixture.actors.transcribed.username);
  await page.getByLabel('Password', { exact: true }).fill(password);
  const [login] = await Promise.all([
    page.waitForResponse(response => response.url().endsWith('/api/v1/auth/login')),
    page.getByRole('button', { name: 'Accedi', exact: true }).click(),
  ]);
  assert.equal(login.status(), 200, await login.text());
  await page.getByRole('button', { name: fixture.campaignName, exact: false }).click();
  await page.getByText(fixture.sheets.transcribed.name, { exact: true }).first().waitFor();
  const tabs = page.getByRole('tablist', { name: 'Sezioni della scheda', exact: true });
  const expected = stage === 'baseline'
    ? ['Generale', 'Azioni', 'Magia', 'Inventario', 'Privilegi', 'Profilo']
    : ['Generale', 'Risorse', 'Magia', 'Inventario', 'Profilo'];
  assert.deepEqual((await tabs.getByRole('tab').allTextContents()).map(text => text.trim()), expected);
  await tabs.getByRole('tab', { name: 'Magia', exact: true }).click();
  assert.equal(await tabs.getByRole('tab', { name: 'Magia', exact: true }).getAttribute('aria-selected'), 'true');
  await tabs.getByRole('tab', { name: 'Generale', exact: true }).click();
  assert.equal(await page.evaluate(() => typeof window.require), 'undefined');
  const userAgent = await page.evaluate(() => navigator.userAgent);
  assert.match(userAgent, /GrimoriaStudio\/0\.5\.1\b/u);
  const { release } = await page.request.get(origin + '/api/v1/status').then(response => response.json());
  const viewport = await page.evaluate(() => ({ width: innerWidth, height: innerHeight }));
  await page.screenshot({ path: join(output, 'scheda.png'), animations: 'disabled' });
  await writeFile(join(output, 'results.json'), JSON.stringify({ platform, userAgent, release, viewport, tabs: expected }, null, 2));
  console.log(`Studio ${platform} connesso alla build ${stage}, login e scheda privata verificati.`);
} finally {
  await inspector?.close().catch(() => {});
  try { process.kill(-studio.pid, 'SIGTERM'); } catch (error) { if (error.code !== 'ESRCH') throw error; }
  await studioExit;
  log.end();
}
