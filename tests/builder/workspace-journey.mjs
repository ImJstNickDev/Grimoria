import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { api, campaignName, password } from './support.mjs';

const origin = process.env.GRIMORIA_PUBLIC_ORIGIN;
const button = (parent, name) => parent.getByRole('button', { name, exact: typeof name === 'string' });
const heading = (page, name) => page.getByRole('heading', { name, exact: true });
const navigation = (page, name) => page.getByRole('navigation', { name, exact: true });
const theme = page => page.getByRole('combobox', { name: 'Tema', exact: true });
const primary = page => navigation(page, 'Navigazione campagna');
const secondary = page => navigation(page, 'Altre sezioni della campagna');
const disclosure = page => page.locator('summary').filter({ hasText: /^Altre sezioni$/u });
const directoryNav = page => navigation(page, 'Area di lavoro');

async function focused(locator) {
  const handle = await locator.elementHandle();
  try {
    await locator.page().waitForFunction(element => document.activeElement === element, handle);
  } finally {
    await handle.dispose();
  }
}

async function capture(page, label) {
  const output = process.env.GRIMORIA_BUILDER_ARTIFACTS;
  if (!output) return;
  await mkdir(output, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path: join(output, `${label}.png`), animations: 'disabled' });
}

async function noHorizontalScroll(page) {
  const [documentWidth, viewportWidth] = await page.evaluate(() => [document.documentElement.scrollWidth, innerWidth]);
  assert.ok(documentWidth <= viewportWidth + 1, `document ${documentWidth}px wider than viewport ${viewportWidth}px`);
}

async function checkSelectedFocus(page) {
  const sheet = button(primary(page), 'Scheda');
  await page.keyboard.press('Tab');
  await sheet.focus();
  assert.ok(await sheet.evaluate(element => {
    const style = getComputedStyle(element);
    return element.matches(':focus-visible') && style.outlineStyle === 'solid' && style.outlineColor === style.color;
  }), 'Il focus sulla scheda selezionata usa il colore di primo piano del tema');
}

async function enterCampaign(page) {
  await button(page, new RegExp(campaignName, 'u')).press('Enter');
  await primary(page).waitFor();
  await heading(page, campaignName).waitFor();
  assert.equal(await directoryNav(page).isVisible(), false);
}

export async function campaignNavigationJourney({ dm, player }) {
  const playerPage = await player.context.newPage();
  const dmPage = await dm.context.newPage();
  for (const page of [playerPage, dmPage]) page.setDefaultTimeout(7500);
  try {
    await playerPage.setViewportSize({ width: 360, height: 800 });
    await playerPage.goto('/');
    await enterCampaign(playerPage);
    await heading(playerPage, 'I tuoi personaggi').waitFor();
    assert.equal(await button(primary(playerPage), 'Scheda').getAttribute('aria-current'), 'page');
    const map = button(primary(playerPage), 'Mappa');
    assert.ok(await map.isDisabled());
    const description = await map.evaluate(control => {
      const ids = control.getAttribute('aria-describedby')?.split(/\s+/u) ?? [];
      return ids.map(id => document.getElementById(id)?.textContent?.trim()).join(' ');
    });
    assert.equal(description, 'Non disponibile');
    await map.dispatchEvent('click');
    assert.equal(await button(primary(playerPage), 'Scheda').getAttribute('aria-current'), 'page');
    for (const name of ['RTDungeon', 'Live', 'Scheda']) {
      const target = button(primary(playerPage), name);
      await target.press('Enter');
      await target.and(playerPage.locator('[aria-current="page"]')).waitFor();
    }
    for (const name of ['Avvia sessione', 'Admin', 'Amministrazione', 'Impostazioni', 'Registro', 'Personaggi']) {
      assert.equal(await button(playerPage, name).count(), 0, name);
    }
    await checkSelectedFocus(playerPage);
    const session = await player.context.newCDPSession(playerPage);
    try {
      await session.send('Emulation.setSafeAreaInsetsOverride', { insets: { left: 8, right: 12, bottom: 32 } });
      const insets = await primary(playerPage).evaluate(element => {
        const style = getComputedStyle(element);
        return [style.paddingLeft, style.paddingRight, style.paddingBottom].map(parseFloat);
      });
      assert.ok(insets[0] >= 8 && insets[1] >= 12 && insets[2] >= 32, JSON.stringify(insets));
      await noHorizontalScroll(playerPage);
      await capture(playerPage, 'nav-player-safe-area-360');
    } finally {
      await session.send('Emulation.setSafeAreaInsetsOverride', { insets: {} });
      await session.detach();
    }
    await capture(playerPage, 'nav-player-360');

    await disclosure(playerPage).press('Enter');
    await button(secondary(playerPage), 'Partecipanti').press('Enter');
    await focused(heading(playerPage, 'Partecipanti'));
    await secondary(playerPage).waitFor({ state: 'hidden' });
    await disclosure(playerPage).press('Enter');
    await button(secondary(playerPage), 'Compendium').focus();
    await playerPage.keyboard.press('Escape');
    await focused(disclosure(playerPage));
    await secondary(playerPage).waitFor({ state: 'hidden' });
    await disclosure(playerPage).press('Enter');
    await button(secondary(playerPage), 'Sessione').press('Enter');
    await focused(heading(playerPage, 'Sessione'));
    assert.equal(await button(playerPage, 'Avvia sessione').count(), 0);
    await button(playerPage, 'Tutte le campagne').press('Enter');
    await focused(heading(playerPage, 'Campagne'));

    await dmPage.goto('/');
    await enterCampaign(dmPage);
    assert.equal(await button(primary(dmPage), 'Sessione').getAttribute('aria-current'), 'page');
    await button(dmPage, 'Avvia sessione').waitFor();
    await button(primary(dmPage), 'RTDungeon').press('Enter');
    await navigation(dmPage, 'Sezioni RTDungeon').waitFor();
    for (const name of ['Scheda', 'Mappa', 'Live']) assert.equal(await button(primary(dmPage), name).count(), 0, name);
    await button(primary(dmPage), 'Personaggi').press('Enter');
    await focused(heading(dmPage, 'Personaggi'));
    await disclosure(dmPage).press('Enter');
    for (const name of ['Inviti', 'Impostazioni', 'Registro']) await button(secondary(dmPage), name).waitFor();
    await capture(dmPage, 'nav-dm-disclosure-1440');
    await button(secondary(dmPage), 'Impostazioni').press('Enter');
    await focused(heading(dmPage, 'Impostazioni'));
    await heading(dmPage, 'Moduli').waitFor();
    await button(dmPage, 'Stato del server').press('Enter');
    await button(dmPage, 'Torna a Grimoria').press('Enter');
    await heading(dmPage, 'Impostazioni').waitFor();
    await button(dmPage, 'Tutte le campagne').press('Enter');
    await focused(heading(dmPage, 'Campagne'));
  } finally {
    await Promise.all([playerPage.close(), dmPage.close()]);
  }
}

async function documentTheme(page, expected) {
  await page.waitForFunction(value => document.documentElement.dataset.theme === value, expected);
  const meta = await page.locator('meta[name="theme-color"]').getAttribute('content');
  assert.match(meta ?? '', /^#[0-9a-f]{6}$/iu);
  return meta;
}

async function expectDensity(page, value) {
  const campaign = page.locator('.campaign-workspace');
  await campaign.and(page.locator(`[data-density="${value}"]`)).waitFor();
}

async function chooseDensity(page, value) {
  const preferences = page.getByRole('region', { name: 'Preferenze', exact: true });
  await preferences.getByLabel('Densità dell’interfaccia').selectOption(value);
  await button(preferences, 'Salva').press('Enter');
  await preferences.getByText('Densità salvata.', { exact: true }).waitFor();
}

export async function playerPreferencesJourney(browser, { player, owner, path }) {
  const playerPage = await player.context.newPage();
  const ownerSession = await browser.newContext({ baseURL: origin, viewport: { width: 1920, height: 1080 } });
  const ownerPage = await ownerSession.newPage();
  for (const page of [playerPage, ownerPage]) page.setDefaultTimeout(7500);
  try {
    await api(ownerSession)('/auth/login', { method: 'POST', body: { username: 'owner-synthetic', password } });
    await playerPage.goto('/');
    const dark = await documentTheme(playerPage, 'dark');
    await enterCampaign(playerPage);
    await expectDensity(playerPage, 'comfortable');
    await button(playerPage, 'Tutte le campagne').press('Enter');
    await button(directoryNav(playerPage), 'Profilo').press('Enter');
    await focused(heading(playerPage, 'Il tuo profilo'));
    assert.equal(await theme(playerPage).inputValue(), 'dark');
    await theme(playerPage).selectOption({ label: 'Celestia' });
    assert.notEqual(await documentTheme(playerPage, 'light'), dark);
    await chooseDensity(playerPage, 'compact');
    await capture(playerPage, 'prefs-celestia-compatta-player-1440');
    await playerPage.reload();
    await documentTheme(playerPage, 'light');
    await enterCampaign(playerPage);
    await expectDensity(playerPage, 'compact');
    await checkSelectedFocus(playerPage);
    await capture(playerPage, 'scheda-celestia-compatta-player-1440');

    await ownerPage.goto('/');
    await documentTheme(ownerPage, 'dark');
    for (const name of ['Amministrazione', 'Manuali', 'Impostazioni istanza']) await button(directoryNav(ownerPage), name).waitFor();
    await capture(ownerPage, 'campagne-shadowfell-owner-1920');
    await enterCampaign(ownerPage);
    await expectDensity(ownerPage, 'comfortable');
    const { value: ownerSettings } = await owner('/settings/me?campaign=' + path.split('/').at(-1));
    assert.equal(ownerSettings.density, null);
  } finally {
    await player.request('/settings/me', { method: 'PUT', body: { density: null } });
    await playerPage.evaluate(() => localStorage.removeItem('grimoria.theme')).catch(() => {});
    await Promise.all([playerPage.close(), ownerSession.close()]);
  }
}

export async function offlineThemeJourney(browser) {
  const context = await browser.newContext({ baseURL: origin, viewport: { width: 320, height: 680 } });
  const page = await context.newPage();
  page.setDefaultTimeout(7500);
  const externalRequests = new Set();
  context.on('request', request => {
    const requestOrigin = new URL(request.url()).origin;
    if (requestOrigin !== origin) externalRequests.add(requestOrigin);
  });
  try {
    await page.goto('/');
    await heading(page, 'Accedi a Grimoria').waitFor();
    await theme(page).selectOption({ label: 'Celestia' });
    const light = await documentTheme(page, 'light');
    await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
    const expectedFonts = ['Marcellus', 'DM Sans Variable', 'Newsreader Variable'];
    const loadedFonts = () => page.evaluate(async families => {
      const faces = await Promise.all(families.map(family => document.fonts.load(`400 20px "${family}"`, 'Grimoria Àè')));
      return faces.map(matches => matches.some(face => face.status === 'loaded'));
    }, expectedFonts);
    assert.deepEqual(await loadedFonts(), expectedFonts.map(() => true), 'Famiglie locali disponibili online');
    await context.setOffline(true);
    const response = await page.reload();
    assert.equal(response.fromServiceWorker(), true);
    assert.equal(await documentTheme(page, 'light'), light);
    assert.deepEqual(await loadedFonts(), expectedFonts.map(() => true), 'Famiglie locali disponibili offline');
    await theme(page).waitFor();
    assert.equal(await theme(page).inputValue(), 'light');
    await noHorizontalScroll(page);
    await capture(page, 'pwa-offline-celestia-320');
    await theme(page).selectOption({ label: 'Shadowfell' });
    assert.notEqual(await documentTheme(page, 'dark'), light);
    await capture(page, 'pwa-offline-shadowfell-320');
    assert.deepEqual([...externalRequests], []);
  } finally {
    await context.close();
  }
}
