import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

// Run against an isolated, uninitialized Grimoria instance serving the production build.
// QA_PLAYWRIGHT_MODULE can point to an existing Playwright installation.

const account = username => ({ username, name: username, password: 'Synthetic fixture passphrase 380!' });
const ownerAccount = account('qa-owner');
const dmAccount = account('qa-dm');
const playerAccount = account('qa-player');
const instanceInvites = '/api/v1/admin/invites';
const campaign = id => `/api/v1/campaigns/${id}`;

async function request(context, path, status, method = 'GET', data) {
  const response = await context.request.fetch(path, { method, data });
  assert.equal(response.status(), status, `${method} ${path.replace(/\?.*/u, '')}`);
  return status === 204 ? undefined : response.json();
}

function workspacePage(page, name) {
  return page.getByRole('navigation', { name: 'Area di lavoro' }).getByRole('button', { name, exact: true });
}

function campaignPage(page, name) {
  return page.getByRole('navigation', { name: 'Navigazione campagna' }).getByRole('button', { name, exact: true });
}

function button(page, name) {
  return page.getByRole('button', { name, exact: true });
}

async function open(page, url, reload = false) {
  for (let attempt = 0; ; attempt += 1) {
    try {
      return await (reload ? page.reload() : page.goto(url));
    } catch (error) {
      // Local container network changes can briefly interrupt Chromium navigation.
      if (attempt === 2 || !String(error.message).includes('ERR_NETWORK_CHANGED')) throw error;
      await delay(250);
    }
  }
}

async function expectTitle(page, title) {
  await page.waitForFunction(title => document.title === title, title);
}

async function decide(page, action, accept, message) {
  const after = page.waitForEvent('dialog', { timeout: 5000 }).then(async dialog => {
    const actual = dialog.message();
    await (accept ? dialog.accept() : dialog.dismiss());
    assert.match(actual, message);
  });
  await Promise.all([after, action()]);
}

async function blocked(controls, expected) {
  await controls.waitFor({ state: 'visible' });
  assert.equal(await controls.locator('xpath=ancestor-or-self::*[@data-pwa-update-blocked]').count() > 0, expected);
}

async function checkText(field, submit, limit, send) {
  const page = field.page();
  const context = page.context();
  const canPaste = context.browser().browserType().name() === 'chromium';
  if (canPaste) await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  for (const [unit, width] of [['a', 1], ['🌘', 1], ['é🌘', 2]]) {
    for (const size of [limit + 1, limit]) {
      const normalized = unit.repeat(Math.floor(size / width)) + 'z'.repeat(size % width);
      const value = '\u0085  ' + normalized + '  \u0085';
      if (canPaste && size > limit) {
        await field.fill('');
        await page.evaluate(text => navigator.clipboard.writeText(text), value);
        await field.press('Control+v');
      } else {
        await field.fill(value);
      }
      assert.equal(await field.inputValue(), value, 'Text stayed editable without truncation');
      if (size > limit) {
        const description = await field.getAttribute('aria-describedby');
        assert.ok(description, 'The excessive length has a field description');
        assert.match(await field.page().locator(`#${description}`).textContent(), new RegExp(String(limit)));
        assert.ok(await submit.isDisabled());
      } else {
        await send(normalized);
      }
    }
  }
}

export async function runWorkspaceRegression(browser, baseURL, setupToken, { updateWorker, only } = {}) {
  const [owner, dm, player] = await Promise.all(Array.from({ length: 3 }, () =>
    browser.newContext({ baseURL, ignoreHTTPSErrors: true })));
  const [page, playerPage] = await Promise.all([owner.newPage(), player.newPage()]);
  for (const context of [owner, dm, player]) context.setDefaultTimeout(7500);
  const run = name => !only || only === name;
  try {
    await open(page, '/');
    if (run('title')) await expectTitle(page, 'Grimoria · Configurazione iniziale');
    const primary = await request(owner, '/api/v1/setup', 201, 'POST', { ...ownerAccount, token: setupToken });
    const registration = await request(owner, instanceInvites, 201, 'POST', { maxUses: 2, expiresInHours: 2 });
    if (run('title')) {
      await open(playerPage, `/#register=${registration.token}`);
      await expectTitle(playerPage, 'Grimoria · Registrazione');
    }
    const dmUser = await request(dm, '/api/v1/auth/register', 201, 'POST', { ...dmAccount, token: registration.token });
    const playerUser = await request(player, '/api/v1/auth/register', 201, 'POST', { ...playerAccount, token: registration.token });
    const demo = await request(owner, '/api/v1/campaigns', 201, 'POST', { name: 'Campagna di prova' });
    for (const [context, role] of [[dm, 'dm'], [player, 'player']]) {
      const invite = await request(owner, `${campaign(demo.id)}/invites`, 201, 'POST', { role, maxUses: 1, expiresInHours: 2 });
      await request(context, '/api/v1/campaign-invites/accept', 200, 'POST', { token: invite.token });
    }

    if (run('title')) {
      const guest = await browser.newContext({ baseURL, ignoreHTTPSErrors: true });
      const guestPage = await guest.newPage();
      await open(guestPage, '/');
      await expectTitle(guestPage, 'Grimoria · Accesso');
      await guest.close();
    }
    await open(page, '/', true);
    await workspacePage(page, 'Campagne').waitFor();
    if (run('title')) {
      const marker = await page.evaluate(() => (window.__qaNavigation = Math.random()));
      await expectTitle(page, 'Grimoria · Campagne');
      await page.getByRole('button', { name: /Campagna di prova/u }).click();
      await expectTitle(page, 'Grimoria · Campagna di prova · Sessione');
      await campaignPage(page, 'Personaggi').click();
      await expectTitle(page, 'Grimoria · Campagna di prova · Personaggi');
      await button(page, 'Stato del server').click();
      await expectTitle(page, 'Grimoria · Stato del server');
      await button(page, 'Torna a Grimoria').click();
      await expectTitle(page, 'Grimoria · Campagna di prova · Personaggi');
      await button(page, 'Tutte le campagne').click();
      await expectTitle(page, 'Grimoria · Campagne');
      assert.equal(await page.evaluate(() => window.__qaNavigation), marker);
      console.log('PASS contextual titles and diagnostics return');
    }

    if (run('drafts') || run('invite')) {
      await workspacePage(page, 'Amministrazione').click();
      const navigateProfile = () => workspacePage(page, 'Profilo').click();
      const navigateAdmin = () => workspacePage(page, 'Amministrazione').click();
      if (run('drafts')) {
        const row = page.getByRole('form', { name: `Modifica account di ${playerAccount.name}` });
        const role = row.getByLabel('Ruolo');
        const access = row.getByLabel('Accesso');
        const update = button(page, 'Aggiorna questa scheda');
        await role.selectOption('admin');
        await blocked(row, true);
        if (updateWorker && browser.browserType().name() === 'chromium') {
          await page.waitForFunction(() => !!navigator.serviceWorker.controller);
          await updateWorker();
          await page.evaluate(async () => (await navigator.serviceWorker.getRegistration()).update());
          await update.waitFor();
          assert.ok(await update.isDisabled());
        }
        await decide(page, navigateProfile, false, /modifiche/u);
        assert.equal(await role.inputValue(), 'admin');
        assert.ok(await button(row, 'Salva').isEnabled());
        await role.selectOption('member');
        await access.selectOption('suspended');
        await blocked(row, true);
        if (updateWorker && browser.browserType().name() === 'chromium') assert.ok(await update.isDisabled());
        await decide(page, navigateProfile, false, /modifiche/u);
        assert.equal(await access.inputValue(), 'suspended');
        assert.ok(await button(row, 'Salva').isEnabled());
        await decide(page, navigateProfile, true, /modifiche/u);

        const density = page.getByLabel('Densità dell’interfaccia');
        await density.selectOption('compact');
        await blocked(density, true);
        if (updateWorker && browser.browserType().name() === 'chromium') assert.ok(await update.isDisabled());
        await decide(page, navigateAdmin, false, /modifiche/u);
        assert.equal(await density.inputValue(), 'compact');
        assert.ok(await button(page, 'Salva').isEnabled());
        await decide(page, navigateAdmin, true, /modifiche/u);
        assert.equal(await role.inputValue(), 'member');
        assert.equal(await access.inputValue(), 'active');
        await navigateProfile();
        assert.equal(await density.inputValue(), '');
        await blocked(density, false);
        if (updateWorker && browser.browserType().name() === 'chromium') assert.ok(await update.isEnabled());
        await navigateAdmin();
        console.log('PASS role, access and density draft confirmation and PWA blockers');
      }

      if (run('invite')) {
        await button(page, 'Crea invito').click();
        const field = page.getByLabel('Link di registrazione');
        await field.waitFor();
        const link = await field.inputValue();
        assert.ok(new URL(link).hash.startsWith('#register='));
        await decide(page, navigateProfile, false, /link di registrazione/u);
        assert.ok(await field.inputValue() === link);
        await decide(page, () => button(page, 'Crea invito').click(), false, /precedente/u);
        assert.ok(await field.inputValue() === link);
        await field.selectText();
        assert.ok(await field.evaluate(node => node.selectionEnd > node.selectionStart));
        const listed = await request(owner, instanceInvites, 200);
        assert.ok(listed.invites.every(invite => !Object.hasOwn(invite, 'token')));
        const rawToken = new URLSearchParams(new URL(link).hash.slice(1)).get('register');
        assert.equal(await page.evaluate(token => {
          return ![JSON.stringify(localStorage), JSON.stringify(sessionStorage), location.href].some(contents => contents.includes(token));
        }, rawToken), true);
        await decide(page, navigateProfile, true, /link di registrazione/u);
        await navigateAdmin();
        await field.waitFor({ state: 'hidden' });
        await button(page, 'Crea invito').click();
        await field.waitFor();
        await owner.grantPermissions(['clipboard-read', 'clipboard-write']).catch(() => undefined);
        await button(page, 'Copia link').click();
        const result = page.getByRole('region', { name: 'Nuovo invito' });
        await result.getByRole('status').waitFor();
        if (browser.browserType().name() === 'chromium') {
          assert.equal(await result.getByRole('status').textContent(), 'Link copiato.');
          assert.equal((await field.inputValue()) === await page.evaluate(() => navigator.clipboard.readText()), true);
        }
        await button(page, 'Nascondi').click();
        await field.waitFor({ state: 'hidden' });
        await button(page, 'Crea invito').click();
        await field.waitFor();
        await button(page, 'Revoca').first().click();
        await field.waitFor({ state: 'hidden' });
        await button(page, 'Crea invito').click();
        await field.waitFor();
        const latest = (await request(owner, instanceInvites, 200)).invites[0];
        await request(owner, instanceInvites + '/' + latest.id, 204, 'DELETE', {});
        await button(page, 'Aggiorna elenco').click();
        await field.waitFor({ state: 'hidden' });

        const accountPath = '/api/v1/admin/accounts/';
        await request(owner, accountPath + dmUser.id, 200, 'PATCH', { role: 'owner' });
        await button(page, 'Crea invito').click();
        await field.waitFor();
        await request(dm, accountPath + primary.id, 200, 'PATCH', { role: 'admin' });
        await page.evaluate(() => window.dispatchEvent(new Event('focus')));
        await button(page, 'Crea invito').waitFor({ state: 'detached' });
        await field.waitFor({ state: 'detached' });
        await request(dm, accountPath + primary.id, 200, 'PATCH', { role: 'owner' });
        await page.evaluate(() => window.dispatchEvent(new Event('focus')));
        await button(page, 'Crea invito').waitFor();
        await field.waitFor({ state: 'detached' });
        await request(owner, accountPath + dmUser.id, 200, 'PATCH', { role: 'member' });

        await button(page, 'Crea invito').click();
        await field.waitFor();
        await decide(page, () => button(page, 'Esci').click(), true, /link di registrazione/u);
        await button(page, 'Accedi').waitFor();
        await request(owner, '/api/v1/auth/login', 200, 'POST', { username: ownerAccount.username, password: ownerAccount.password });
        await open(page, '/', true);
        await navigateAdmin();
        await button(page, 'Crea invito').waitFor();
        await field.waitFor({ state: 'detached' });
        console.log('PASS one-time instance invite confirmation, copying, concealment and revocation');
      }
      await workspacePage(page, 'Campagne').click();
    }

    if (run('unicode')) {
      const field = page.getByLabel('Nome della campagna');
      await checkText(field, button(page, 'Crea campagna'), 100, async value => {
        await button(page, 'Crea campagna').click();
        await page.getByRole('heading', { name: value, exact: true }).waitFor();
        await button(page, 'Tutte le campagne').click();
      });
      await open(playerPage, '/');
      await playerPage.getByRole('button', { name: /Campagna di prova/u }).click();
      await campaignPage(playerPage, 'Scheda').click();
      await checkText(playerPage.getByLabel('Nome del personaggio'), button(playerPage, 'Crea personaggio'), 100, async value => {
        const reply = playerPage.waitForResponse(response => response.url().endsWith('/characters') && response.request().method() === 'POST');
        await button(playerPage, 'Crea personaggio').click();
        assert.equal((await (await reply).json()).name === value, true);
      });
      await playerPage.getByText('Altre sezioni', { exact: true }).click();
      await playerPage.getByRole('navigation', { name: 'Altre sezioni della campagna' })
        .getByRole('button', { name: 'Partecipanti', exact: true }).click();
      await playerPage.getByLabel('Come vuoi apparire alla campagna?').selectOption('alias');
      await checkText(playerPage.getByLabel('Alias narrativo'), button(playerPage, 'Salva identità'), 100, async value => {
        const reply = playerPage.waitForResponse(response => response.url().endsWith('/identity') && response.request().method() === 'PUT');
        await button(playerPage, 'Salva identità').click();
        const saved = await reply;
        assert.equal(saved.status(), 200);
        assert.ok((await saved.json()).alias === value);
        const identity = await request(player, `${campaign(demo.id)}/identity`, 200);
        assert.ok(identity.alias === value);
      });

      const live = await request(owner, `${campaign(demo.id)}/sessions`, 200, 'POST', {});
      await page.getByRole('button', { name: /Campagna di prova/u }).click();
      const recipient = page.getByLabel('Destinatario');
      await recipient.selectOption(playerUser.id);
      const send = button(page, 'Invia notifica');
      await checkText(page.getByLabel('Messaggio'), send, 2000, async value => {
        await send.click();
        await page.getByText('Notifica inviata.', { exact: true }).waitFor();
        const stored = await request(player, `${campaign(demo.id)}/sessions/${live.id}/notifications`, 200);
        assert.ok(stored.notifications.some(notification => notification.message === value));
      });
      await button(page, 'Tutte le campagne').click();
      console.log('PASS Unicode limits and server round-trips');
    }

    if (run('focus')) {
      await page.getByRole('button', { name: /Campagna di prova/u }).click();
      await campaignPage(page, 'Allegati').click();
      const field = page.getByLabel('File', { exact: true });
      const upload = name => request(dm, `${campaign(demo.id)}/assets`, 201, 'POST', {
        name, mediaType: 'text/plain', content: Buffer.from('Synthetic upload.').toString('base64'), audience: 'campaign',
      });
      await field.setInputFiles({ name: 'draft.txt', mimeType: 'text/plain', buffer: Buffer.from('Local draft.') });
      await field.focus();
      const shared = await upload('shared.txt');
      const download = page.getByRole('link', { name: 'Scarica shared.txt' });
      await download.waitFor();
      assert.equal(await field.evaluate(node => document.activeElement === node && node.files[0]?.name === 'draft.txt'), true);
      await download.focus();
      await upload('second.txt');
      await page.getByRole('link', { name: 'Scarica second.txt' }).waitFor();
      assert.equal(await download.evaluate(node => document.activeElement === node), true);
      await request(dm, `${campaign(demo.id)}/assets/${shared.id}`, 204, 'DELETE');
      await download.waitFor({ state: 'hidden' });
      await page.waitForFunction(() => document.activeElement?.matches('[aria-label="Allegati"]'));
      await page.route('**/assets', async route => {
        await button(page, 'Tutte le campagne').focus();
        return route.continue();
      }, { times: 1 });
      await field.focus();
      await upload('third.txt');
      await page.getByRole('link', { name: 'Scarica third.txt' }).waitFor();
      assert.equal(await button(page, 'Tutte le campagne').evaluate(node => document.activeElement === node), true);
      assert.equal(await field.evaluate(node => node.files[0]?.name), 'draft.txt');
      const assistantPage = await dm.newPage();
      await open(assistantPage, '/');
      await assistantPage.getByRole('button', { name: /Campagna di prova/u }).click();
      await campaignPage(assistantPage, 'Allegati').click();
      const revokedField = assistantPage.getByLabel('File', { exact: true });
      await revokedField.setInputFiles({ name: 'another-draft.txt', mimeType: 'text/plain', buffer: Buffer.from('Local draft.') });
      await revokedField.focus();
      await request(owner, campaign(demo.id) + '/members/' + dmUser.id, 204, 'DELETE', {});
      await assistantPage.getByRole('heading', { name: 'Campagne', exact: true }).waitFor();
      await revokedField.waitFor({ state: 'detached' });
      await assistantPage.getByText('L’accesso alla campagna è terminato.').waitFor();
      console.log('PASS realtime focus and selected file across two Dungeon Master accounts');
    }
    assert.ok(dmUser.id);
  } finally {
    await Promise.all([owner.close(), dm.close(), player.close()]);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  assert.ok(process.env.QA_BASE_URL && process.env.QA_SETUP_TOKEN, 'Set QA_BASE_URL and QA_SETUP_TOKEN for a fresh test instance');
  const browserType = process.env.QA_BROWSER ?? 'chromium';
  const playwright = await import(process.env.QA_PLAYWRIGHT_MODULE ?? 'playwright');
  const browser = await playwright[browserType].launch({ executablePath: process.env.QA_BROWSER_PATH });
  try {
    await runWorkspaceRegression(browser, process.env.QA_BASE_URL, process.env.QA_SETUP_TOKEN, { only: process.env.QA_ONLY });
  } finally {
    await browser.close();
  }
}
