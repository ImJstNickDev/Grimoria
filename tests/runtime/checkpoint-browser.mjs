import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { api } from '../builder/support.mjs';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

const stage = process.argv[2];
assert.ok(['baseline', 'candidate'].includes(stage), 'Usage: node checkpoint-browser.mjs baseline|candidate');
const baseline = await readBaseline();
const caster = stage === 'candidate' ? JSON.parse(await readFile(join(evidence, 'caster.json'), 'utf8')) : null;
const output = join(evidence, stage + '-screens');
await mkdir(output, { recursive: true });

const executablePath = process.env.GRIMORIA_QA_CHROMIUM;
const browser = await playwright.chromium.launch({ executablePath });
const screenshots = [];
const errors = [];
const sessions = new Map();
const cases = stage === 'baseline'
  ? [{ width: 1280, height: 800, theme: 'dark', density: 'comfortable' }]
  : [
    { width: 1280, height: 800, theme: 'dark', density: 'comfortable', allTabs: true },
    { width: 820, height: 1180, theme: 'light', density: 'comfortable', touch: true },
    { width: 1180, height: 820, theme: 'dark', density: 'compact', touch: true },
    { width: 360, height: 800, theme: 'light', density: 'compact', touch: true },
    { width: 320, height: 740, theme: 'dark', density: 'comfortable', touch: true },
  ];
const tabs = stage === 'baseline'
  ? ['Generale', 'Azioni', 'Magia', 'Inventario', 'Privilegi', 'Profilo']
  : ['Generale', 'Risorse', 'Magia', 'Inventario', 'Profilo'];

async function newActor(kind, options) {
  const { width, height, theme, density, touch } = options;
  const context = await browser.newContext({
    baseURL: origin, locale: 'it-IT', timezoneId: 'Europe/Rome',
    viewport: { width, height }, hasTouch: touch, isMobile: touch,
    storageState: sessions.get(kind),
  });
  const actor = kind === 'caster' ? caster.actor : baseline.actors[kind];
  let request;
  if (sessions.has(kind)) {
    request = api(context);
    assert.equal((await request('/auth/me')).value.id, actor.id);
  } else {
    request = await signIn(context, actor);
    sessions.set(kind, await context.storageState());
  }
  if (density) await request('/settings/me', { method: 'PUT', body: { density } });
  await context.addInitScript(preference => {
    localStorage.setItem('grimoria.theme', preference);
  }, theme);
  const page = await context.newPage();
  page.setDefaultTimeout(10_000);
  page.on('pageerror', error => errors.push(error.message));
  return { context, page, request };
}

function navigation(page) {
  return page.getByRole('tablist', { name: 'Sezioni della scheda' });
}

async function enter(page) {
  await page.goto('/');
  await page.getByRole('button', { name: baseline.campaignName, exact: false }).click();
}

async function screenshot(page, name, options, { fullPage = false } = {}) {
  const actual = await page.evaluate(async () => {
    await document.fonts.ready;
    return {
      viewport: document.documentElement.clientWidth, width: document.documentElement.scrollWidth,
      theme: document.documentElement.dataset.theme,
      density: document.querySelector('.campaign-workspace')?.dataset.density,
    };
  });
  assert.equal(actual.theme, options.theme);
  assert.equal(actual.density, options.density);
  assert.ok(actual.width <= options.width + 1, `${name} overflow: ${actual.width} / ${options.width}`);
  assert.ok(actual.viewport <= options.width, `${name} viewport expanded: ${actual.viewport} / ${options.width}`);
  const file = name + '.png';
  // The sticky sheet uses scroll-linked transforms to clip content behind its artwork.
  await page.screenshot({ path: join(output, file), fullPage });
  screenshots.push({ file, fullPage, ...options });
}

async function verifyStickyHeader(page, prefix, options) {
  const full = page.locator('.hero-extended:not([inert]) .hero');
  const compact = page.locator('.pinned .hero.compact');
  const heroes = page.locator('.game-sheet .hero:visible');
  await full.waitFor();
  assert.equal(await heroes.count(), 1);
  for (let cycle = 0; cycle < 3; cycle++) {
    await page.evaluate(() => window.scrollTo(0, 1000));
    await compact.waitFor();
    assert.equal(await heroes.count(), 1);
    if (cycle === 0 && (options.width === 1280 || options.width === 820 || options.width === 320)) {
      await screenshot(page, prefix + '-testata-compatta', options);
    }
    await page.evaluate(() => window.scrollTo(0, 0));
    await full.waitFor();
    assert.equal(await heroes.count(), 1);
  }

  const general = navigation(page).getByRole('tab', {name: 'Generale'});
  const profile = navigation(page).getByRole('tab', {name: 'Profilo'});
  await general.press('End');
  await page.getByRole('tabpanel', {name: 'Profilo'}).waitFor();
  assert.equal(await profile.getAttribute('aria-selected'), 'true');
  await profile.press('Home');
  await page.getByRole('tabpanel', {name: 'Generale'}).waitFor();
  assert.equal(await general.getAttribute('aria-selected'), 'true');
}

try {
  for (const options of cases) {
    const { context, page } = await newActor('transcribed', options);
    await enter(page);
    await navigation(page).waitFor();
    assert.deepEqual((await navigation(page).getByRole('tab').allTextContents()).map(text => text.trim()), tabs);
    await page.getByText(baseline.sheets.transcribed.name, { exact: true }).first().waitFor();
    const prefix = `${options.width}x${options.height}-${options.theme}-${options.density}`;
    await screenshot(page, prefix + '-generale', options);
    if (stage === 'candidate') await verifyStickyHeader(page, prefix, options);
    if (options.allTabs) {
      for (const label of tabs.slice(1)) {
        const tab = navigation(page).getByRole('tab', { name: label, exact: true });
        await tab.click();
        assert.equal(await tab.getAttribute('aria-selected'), 'true');
        await screenshot(page, prefix + '-' + label.toLowerCase(), options);
      }
    }
    await context.close();
  }

  const options = { width: 1280, height: 800, theme: 'dark', density: 'comfortable' };
  const roles = [
    ['guided', baseline.sheets.guided.name],
    ['dm', baseline.sheets.transcribed.name],
    ['secondDm', baseline.sheets.guided.name],
  ];
  for (const [kind, name] of roles) {
    const { context, page } = await newActor(kind, options);
    await enter(page);
    if (kind !== 'guided') {
      await page.getByRole('navigation', { name: 'Navigazione campagna' })
        .getByRole('button', { name: 'Personaggi', exact: true }).click();
      await page.getByRole('button', { name: 'Apri scheda di ' + name, exact: true }).click();
    }
    await navigation(page).waitFor();
    await page.getByText(name, { exact: true }).filter({ visible: true }).first().waitFor();
    await screenshot(page, kind, options);
    await context.close();
  }
  if (caster) {
    const tablet = { width: 1180, height: 820, theme: 'light', density: 'comfortable', touch: true };
    const { context, page, request } = await newActor('caster', tablet);
    await enter(page);
    await navigation(page).waitFor();
    await page.getByText(caster.name, { exact: true }).first().waitFor();
    await page.getByRole('group', { name: 'Dadi Vita' }).waitFor();
    await screenshot(page, 'nerea-guidata-generale', tablet);
    await navigation(page).getByRole('tab', { name: 'Magia', exact: true }).tap();
    const level = page.getByRole('region', { name: 'Incantesimi di livello 1', exact: true });
    const opener = level.getByRole('button', { name: /Piega delle correnti/u });
    await opener.waitFor();
    await screenshot(page, 'nerea-guidata-magia', tablet);
    const runtime = baseline.path + '/characters/' + caster.id + '/runtime';
    const original = (await request(runtime)).value;
    await opener.tap();
    const description = page.getByRole('dialog', { name: 'Piega delle correnti', exact: true });
    await description.waitFor();
    await screenshot(page, 'nerea-guidata-incantesimo', tablet);
    await page.keyboard.press('Escape');
    await description.waitFor({ state: 'hidden' });
    const after = (await request(runtime)).value;
    assert.deepEqual(after.resources, original.resources, 'La consultazione lascia invariati i saldi');
    await context.close();
  }
  assert.deepEqual(errors, []);
  await writeFile(join(output, 'screenshots.json'), JSON.stringify({ chromium: browser.version(), screenshots }, null, 2));
  console.log(`Verificati ${screenshots.length} viewport della build ${stage} e accessi da quattro ruoli.`);
} finally {
  await browser.close();
}
