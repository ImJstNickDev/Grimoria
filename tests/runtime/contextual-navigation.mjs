import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir } from 'node:fs/promises';
import { EventEmitter, once } from 'node:events';
import { join } from 'node:path';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

const fixture = await readBaseline();
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const output = join(evidence, 'rest-recovery');
await mkdir(output, { recursive: true });

try {
  const dm = await browser.newContext({ baseURL: origin });
  const request = await signIn(dm, fixture.actors.dm);
  const policyPath = fixture.path + '/game/policy';
  const { value: policy } = await request(policyPath);
  await request(policyPath, { method: 'PUT', body: {
    protocolVersion: 1, commandId: randomUUID(), expectedRevision: policy.revision,
    expectedMembershipEpoch: policy.membershipEpoch, outsideSession: true,
    actions: { ...policy.actions, profile: true }, details: policy.details,
  } });
  await dm.close();
  for (const [role, width, height] of [['transcribed', 1280, 800], ['transcribed', 820, 1180], ['dm', 360, 800]]) {
    const context = await browser.newContext({ baseURL: origin, viewport: { width, height }, hasTouch: true });
    await signIn(context, fixture.actors[role]);
    const page = await context.newPage();
    page.setDefaultTimeout(7500);
    const header = page.locator('.campaign-header');
    const back = header.getByRole('button', { name: 'Tutti i personaggi', exact: true });
    const exit = header.getByRole('button', { name: 'Tutte le campagne', exact: true });
    await page.goto('/');
    await page.getByRole('button', { name: fixture.campaignName }).click();
    if (role === 'dm') {
      await page.getByRole('navigation', { name: 'Navigazione campagna' }).getByRole('button', { name: 'Personaggi', exact: true }).click();
      await page.getByRole('button', { name: 'Apri scheda di '+fixture.sheets.transcribed.name, exact: true }).click();
    }
    await back.waitFor();
    await page.locator('.hero-extended .hero').waitFor();
    await page.evaluate(() => document.fonts.ready);
    assert.equal(await page.getByRole('button', { name: 'Tutti i personaggi', exact: true }).count(), 1);
    const gap = await page.evaluate(() => {
      const rail = document.querySelector('.campaign-dm-navigation') ?? document.querySelector('.campaign-header');
      return document.querySelector('.companion-page').getBoundingClientRect().top - rail.getBoundingClientRect().bottom;
    });
    assert.ok(Math.abs(gap) <= 1, 'Spazio fra barra e scheda: '+gap);
    await page.screenshot({path:join(output, 'navigazione-'+role+'-'+width+'.png')});
    for (let cycle=0; cycle<2; cycle++) {
      await page.evaluate(() => window.scrollTo(0, 1200));
      await page.locator('.pinned .hero.compact').waitFor();
      await page.evaluate(() => window.scrollTo(0, 0));
      await page.locator('.hero-extended:not([inert]) .hero').waitFor();
      assert.equal(await page.locator('.pinned .hero.compact:visible').count(), 0);
    }
    if (width === 820) {
      await page.getByRole('tab', {name:'Profilo', exact:true}).click();
      await page.getByText('Modifica profilo', {exact:true}).click();
      const eyes = page.locator('.profile-editor').getByRole('textbox', {name:'Occhi',exact:true});
      const edited = 'Prova ' + randomUUID();
      await eyes.fill(edited);
      const canceled = page.waitForEvent('dialog').then(dialog => dialog.dismiss());
      await Promise.all([canceled, back.click()]);
      assert.equal(await eyes.inputValue(), edited);
      // Hold the real write in flight while the player uses the campaign back button.
      const writes = new EventEmitter();
      const intercepted = once(writes, 'saving');
      await page.route('**/game/characters/*/profile', async route => {
        if (route.request().method() === 'PUT') {
          const release = once(writes, 'release');
          writes.emit('saving');
          await release;
        }
        await route.continue();
      });
      const saved = page.waitForResponse(response => response.request().method() === 'PUT' && response.url().endsWith('/profile'));
      await page.getByRole('button', {name:'Salva profilo', exact:true}).click();
      await intercepted;
      try {
        await back.click();
        assert.equal(await page.locator('.profile-editor[data-builder-writing]').count(), 1);
      } finally {
        writes.emit('release');
      }
      assert.equal((await saved).status(), 200);
      await page.getByRole('button', {name:'Salva profilo', exact:true}).waitFor();
      await eyes.fill('Seconda modifica da scartare');
      page.once('dialog', dialog => dialog.accept());
    }
    await back.click();
    const roster = page.getByRole('heading', { name: role === 'dm' ? 'Personaggi della campagna' : 'I tuoi personaggi', exact:true });
    await roster.waitFor();
    assert.ok(await roster.evaluate(el => el === document.activeElement));
    await exit.click();
    await page.getByRole('heading', {name:'Campagne',exact:true}).waitFor();
    await context.close();
  }
} finally {
  await browser.close();
}
console.log('Verificati rientro e focus per scheda automatica e scelta, modifiche del Profilo, scorrimento e altezza utile.');
