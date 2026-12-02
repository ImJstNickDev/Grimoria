import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { campaignName, createDraft, saveDraft } from './support.mjs';

const button = (parent, name) => parent.getByRole('button', { name, exact: typeof name === 'string' });
const heading = (page, name) => page.getByRole('heading', { name, exact: true });
const nativeGuard = page => page.evaluate(() => {
  const event = new Event('beforeunload', { cancelable: true });
  window.dispatchEvent(event);
  return event.defaultPrevented;
});

async function assertFocus(locator) {
  const element = await locator.elementHandle();
  await locator.page().waitForFunction(node => document.activeElement === node, element);
  await element.dispose();
}

async function begin(page, drafts) {
  const response = page.waitForResponse(item =>
    item.request().method() === 'POST' && new URL(item.url()).pathname === '/api/v1' + drafts);
  await button(page, 'Creazione guidata').click();
  const creation = await response;
  assert.equal(creation.status(), 201);
  await heading(page, 'Specie').waitFor();
  return creation.json();
}

async function openExit(page) {
  await button(page, 'Torna ai personaggi').click();
  const dialog = page.getByRole('dialog', { name: 'Uscire dal Character Builder?' });
  await dialog.waitFor();
  await assertFocus(button(dialog, 'Annulla'));
  return dialog;
}

async function inspectWizardFooter(page) {
  const nav = page.getByRole('navigation', { name: 'Navigazione della creazione guidata' });
  const footer = nav.locator('..');
  for (const step of ['Livello', 'Classe', 'Background', 'Punteggi di caratteristica']) {
    await button(nav, 'Avanti').tap();
    await assertFocus(heading(page, step));
  }
  await page.getByLabel('Metodo per i punteggi', { exact: true }).selectOption('physical-rolls');
  const lastScore = page.getByLabel('Base Carisma', { exact: true });
  await page.setViewportSize({ width: 360, height: 800 });
  await page.evaluate(() => window.scrollTo(0, 100));
  await page.waitForFunction(() => window.scrollY > 0);
  for (const name of ['Indietro', 'Salva bozza', 'Avanti']) {
    const bounds = await button(nav, name).boundingBox();
    assert.ok(bounds && bounds.height >= 44 && bounds.y >= 0 && bounds.y + bounds.height <= 801, name);
  }
  const artifacts = process.env.GRIMORIA_BUILDER_ARTIFACTS;
  if (artifacts) {
    await mkdir(artifacts, { recursive: true });
    await page.screenshot({ path: join(artifacts, 'footer-punteggi-360.png'), animations: 'disabled' });
  }
  const cdp = await page.context().newCDPSession(page);
  try {
    await cdp.send('Emulation.setSafeAreaInsetsOverride', { insets: { left: 8, right: 12, bottom: 32 } });
    const safeArea = await footer.evaluate(element => {
      const styles = getComputedStyle(element);
      return [styles.paddingLeft, styles.paddingRight, styles.paddingBottom].map(parseFloat);
    });
    assert.ok(safeArea[0] >= 8 && safeArea[1] >= 12 && safeArea[2] >= 32, JSON.stringify(safeArea));
    if (artifacts) await page.screenshot({ path: join(artifacts, 'footer-area-sicura-360.png'), animations: 'disabled' });
    await cdp.send('Emulation.setPageScaleFactor', { pageScaleFactor: 2 });
    await page.waitForFunction(() => window.visualViewport.scale === 2);
    await lastScore.evaluate(input => input.scrollIntoView({ block: 'center', inline: 'nearest' }));
    await lastScore.focus();
    await assertFocus(lastScore);
    const visible = await lastScore.evaluate(input => {
      const box = input.getBoundingClientRect();
      const { offsetTop, offsetLeft, height, width } = window.visualViewport;
      return box.bottom > offsetTop && box.top < offsetTop + height && box.right > offsetLeft && box.left < offsetLeft + width;
    });
    assert.ok(visible, 'Il campo resta raggiungibile con zoom visivo al 200%');
    if (artifacts) await page.screenshot({ path: join(artifacts, 'footer-zoom-200-360.png'), animations: 'disabled' });
  } finally {
    await cdp.send('Emulation.setPageScaleFactor', { pageScaleFactor: 1 });
    await cdp.send('Emulation.setSafeAreaInsetsOverride', { insets: {} });
    await cdp.detach();
    await page.evaluate(() => window.scrollTo(0, 100));
  }
  const behindToolbar = await lastScore.evaluate(input => {
    const toolbar = document.querySelector('.wizard-footer');
    window.scrollBy(0, input.getBoundingClientRect().top - toolbar.getBoundingClientRect().top - 2);
    return input.getBoundingClientRect().top > toolbar.getBoundingClientRect().top;
  });
  assert.equal(behindToolbar, true);
  await page.getByLabel('Base Saggezza', { exact: true }).evaluate(input => input.focus({ preventScroll: true }));
  await page.keyboard.press('Tab');
  await assertFocus(lastScore);
  const focusedScore = await lastScore.boundingBox();
  const toolbarAtFocus = await footer.boundingBox();
  assert.ok(focusedScore && toolbarAtFocus && focusedScore.y + focusedScore.height <= toolbarAtFocus.y + 1,
    'Tab mostra il campo raggiunto sopra la barra');

  await lastScore.evaluate(input => input.scrollIntoView({ block: 'end' }));
  const scoreBounds = await lastScore.boundingBox();
  const stickyFooter = await footer.boundingBox();
  assert.ok(scoreBounds && stickyFooter && scoreBounds.y + scoreBounds.height <= stickyFooter.y + 1);

  await lastScore.focus();
  await page.evaluate(() => {
    const viewport = window.visualViewport;
    Object.defineProperty(viewport, 'height', { value: 260, configurable: true });
    viewport.dispatchEvent(new Event('resize'));
  });
  try {
    await page.waitForFunction(() => getComputedStyle(document.querySelector('.wizard-footer')).position === 'static');
    if (artifacts) await page.screenshot({ path: join(artifacts, 'footer-tastiera-simulata-360.png'), animations: 'disabled' });
    await assertFocus(lastScore);
    await lastScore.fill('12');
    assert.equal(await lastScore.inputValue(), '12');
  } finally {
    await page.evaluate(() => {
      const viewport = window.visualViewport;
      delete viewport.height;
      viewport.dispatchEvent(new Event('resize'));
    });
  }
  await page.waitForFunction(() => getComputedStyle(document.querySelector('.wizard-footer')).position === 'sticky');
  for (const viewport of [{ width: 820, height: 1180 }, { width: 1180, height: 820 }]) {
    await page.setViewportSize(viewport);
    await lastScore.evaluate(input => input.scrollIntoView({ block: 'end' }));
    const score = await lastScore.boundingBox();
    const toolbar = await footer.boundingBox();
    assert.ok(toolbar && toolbar.y + toolbar.height <= viewport.height + 1);
    assert.ok(score && score.y + score.height <= toolbar.y + 1);
  }
}

export async function guidedExitJourney({ exitBuilder: actor, path }) {
  const page = await actor.context.newPage();
  const drafts = path + '/builder/drafts';
  const writes = [];
  page.on('request', request => {
    if (['PUT', 'DELETE'].includes(request.method()) && new URL(request.url()).pathname.startsWith('/api/v1' + drafts + '/')) {
      writes.push(request.method());
    }
  });
  try {
    await page.goto('/');
    await button(page, new RegExp(campaignName, 'u')).click();
    await button(page.getByRole('navigation', { name: 'Navigazione campagna' }), 'Scheda').click();
    const roster = heading(page, 'I tuoi personaggi');
    await roster.waitFor();
    await page.getByText('Diretta sincronizzata', { exact: true }).waitFor({ state: 'attached' });
    const creationUrl = url => url.pathname === '/api/v1' + drafts;
    const failedCreation = async route => {
      if (route.request().method() !== 'POST') return route.continue();
      await route.fulfill({ status: 503, json: { error: { code: 'unavailable' } } });
    };
    await page.route(creationUrl, failedCreation);
    await button(page, 'Creazione guidata').click();
    await assertFocus(heading(page, 'Character Builder'));
    await page.getByRole('alert').waitFor();
    await button(page, 'Torna ai personaggi').click();
    await assertFocus(roster);
    await page.unroute(creationUrl, failedCreation);

    const newDraft = await begin(page, drafts);
    await assertFocus(heading(page, 'Character Builder'));
    assert.equal(await page.getByRole('navigation', { name: 'Navigazione campagna' }).count(), 0);
    assert.equal(await page.getByRole('navigation', { name: 'Area di lavoro' }).count(), 0);
    assert.equal(await page.getByRole('heading', { level: 1 }).count(), 1);
    assert.equal(await nativeGuard(page), true);

    await button(page, 'Avanti').click();
    await assertFocus(heading(page, 'Livello'));
    const compendium = page.getByRole('dialog', { name: 'Compendium', exact: true });
    await button(page, 'Consulta il Compendium').click();
    await compendium.getByLabel('Cerca nel Compendium').fill('Lanternaio');
    await button(compendium, /Lanternaio della bruma/u).click();
    await heading(compendium, 'Lanternaio della bruma').waitFor();
    await button(compendium, 'Torna al Character Builder').click();
    await assertFocus(button(page, 'Consulta il Compendium'));
    await heading(page, 'Livello').waitFor();

    let dialog = await openExit(page);
    await page.mouse.click(2, 2);
    assert.equal(await dialog.isVisible(), true);
    for (let index = 0; index < 5; index += 1) {
      await page.keyboard.press('Tab');
      assert.equal(await dialog.evaluate(el => el.contains(document.activeElement)), true);
    }
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
    await assertFocus(button(page, 'Torna ai personaggi'));
    assert.equal(writes.length, 0);

    dialog = await openExit(page);
    const draftApi = '/api/v1' + drafts + '/' + newDraft.id;
    const draftUrl = url => url.pathname === draftApi;
    const failWrite = async route => {
      if (route.request().method() !== 'PUT') return route.continue();
      await route.fulfill({ status: 503, json: { error: { code: 'unavailable' } } });
    };
    await page.route(draftUrl, failWrite);
    await button(dialog, 'Salva ed esci').click();
    await dialog.getByRole('alert').waitFor();
    assert.equal(await nativeGuard(page), true);
    await page.unroute(draftUrl, failWrite);

    let resumeWrite;
    const pending = new Promise(resolve => { resumeWrite = resolve; });
    const slowWrite = async route => {
      if (route.request().method() === 'PUT') await pending;
      await route.continue();
    };
    await page.route(draftUrl, slowWrite);
    try {
      await button(dialog, 'Salva ed esci').click();
      assert.equal(await button(dialog, 'Salva ed esci').isDisabled(), true);
      assert.equal(await button(dialog, 'Scarta nuova bozza').isDisabled(), true);
      assert.equal(await button(dialog, 'Annulla').isDisabled(), true);
      await button(dialog, 'Salva ed esci').dispatchEvent('click');
      await page.keyboard.press('Escape');
      assert.equal(await dialog.isVisible(), true);
      assert.equal(await nativeGuard(page), true);
    } finally {
      resumeWrite();
    }
    await assertFocus(roster);
    await page.unroute(draftUrl, slowWrite);
    const { value: saved } = await actor.request(drafts + '/' + newDraft.id);
    assert.equal(saved.revision, newDraft.revision + 1);
    assert.equal(saved.name, '');
    assert.equal(saved.wizardStep, 'level');
    assert.deepEqual(writes, ['PUT', 'PUT']);

    const resume = button(page, 'Riprendi bozza Creazione guidata');
    await resume.click();
    await heading(page, 'Livello').waitFor();
    await button(page, 'Torna ai personaggi').click();
    await roster.waitFor();
    assert.deepEqual(writes, ['PUT', 'PUT']);

    await resume.click();
    await heading(page, 'Livello').waitFor();
    await button(page, 'Indietro').click();
    dialog = await openExit(page);
    await button(dialog, 'Scarta modifiche').click();
    await roster.waitFor();
    const { value: reread } = await actor.request(drafts + '/' + newDraft.id);
    assert.deepEqual([reread.revision, reread.wizardStep], [saved.revision, 'level']);
    assert.deepEqual(writes, ['PUT', 'PUT']);

    const untouched = await begin(page, drafts);
    dialog = await openExit(page);
    await button(dialog, 'Scarta nuova bozza').click();
    await roster.waitFor();
    await actor.request(drafts + '/' + untouched.id, { status: 404 });

    const alreadyOpened = await createDraft(actor, path, { mode: 'guided', name: 'Bozza ripresa', provisional: true });
    await page.reload();
    await button(page, new RegExp(campaignName, 'u')).click();
    await button(page.getByRole('navigation', { name: 'Navigazione campagna' }), 'Scheda').click();
    const reopenedDraftApi = '/api/v1' + drafts + '/' + alreadyOpened.id;
    const reopenedDraftUrl = url => url.pathname === reopenedDraftApi;
    const unavailableRead = async route => route.fulfill({ status: 503, json: { error: { code: 'unavailable' } } });
    await page.route(reopenedDraftUrl, unavailableRead);
    await button(page, 'Riprendi bozza Bozza ripresa').click();
    await heading(page, 'Character Builder').waitFor();
    await page.getByRole('alert').waitFor();
    assert.equal(await button(page, 'Torna ai personaggi').isEnabled(), true);
    await page.unroute(reopenedDraftUrl, unavailableRead);
    await button(page, 'Riprova').click();
    await heading(page, 'Specie').waitFor();
    await button(page, 'Torna ai personaggi').click();
    await roster.waitFor();
    await actor.request(drafts + '/' + alreadyOpened.id);

    const shared = await begin(page, drafts);
    await button(page, 'Avanti').click();
    dialog = await openExit(page);
    const revised = await saveDraft(actor, path, shared, { name: 'Salvata in un’altra sessione', wizardStep: 'species' });
    await button(dialog, 'Scarta nuova bozza').click();
    await dialog.getByRole('alert').waitFor();
    await button(dialog, 'Annulla').click();
    await heading(page, 'Livello').waitFor();
    dialog = await openExit(page);
    await button(dialog, 'Scarta modifiche').click();
    await roster.waitFor();
    const { value: preserved } = await actor.request(drafts + '/' + shared.id);
    assert.equal(preserved.revision, revised.revision);
    assert.equal(preserved.name, revised.name);

    const conflictingSave = await begin(page, drafts);
    await button(page, 'Avanti').click();
    dialog = await openExit(page);
    const competingSave = await saveDraft(actor, path, conflictingSave, { name: 'Modifica concorrente', wizardStep: 'species' });
    await button(dialog, 'Salva ed esci').click();
    await dialog.getByRole('alert').waitFor();
    await button(dialog, 'Scarta modifiche').waitFor();
    await button(dialog, 'Annulla').click();
    await heading(page, 'Livello').waitFor();
    dialog = await openExit(page);
    await button(dialog, 'Scarta modifiche').click();
    await roster.waitFor();
    const { value: winner } = await actor.request(drafts + '/' + conflictingSave.id);
    assert.deepEqual([winner.revision, winner.name, winner.wizardStep], [competingSave.revision, 'Modifica concorrente', 'species']);

    const footerDraft = await begin(page, drafts);
    await inspectWizardFooter(page);
    dialog = await openExit(page);
    await button(dialog, 'Scarta nuova bozza').click();
    await roster.waitFor();
    await actor.request(drafts + '/' + footerDraft.id, { status: 404 });
  } finally {
    await page.close();
  }
}
