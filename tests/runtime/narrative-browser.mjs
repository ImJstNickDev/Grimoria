import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { playwright, origin, signIn, readBaseline, evidence } from './checkpoint-fixture.mjs';
import { password, api } from '../builder/support.mjs';

// This probe publishes private material to synthetic fixture characters and records physical totals.
assert.ok(/^http:\/\/127\.0\.0\.1:\d+$/.test(origin), 'Use a dedicated local v0.5.2 migration fixture');
const baseline = await readBaseline(),
  { path, actors, campaignName } = baseline;
assert.equal(baseline.actors.transcribed.username, 'player-guided');
assert.equal(baseline.actors.guided.username, 'player-reconstruct');
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const errors = [],
  checks = [],
  run = Date.now().toString(36);
const folder = join(evidence, 'visual'),
  source = await readFile(new URL('../../apps/web/src/assets/grimoria-atlas.webp', import.meta.url));
await mkdir(folder, { recursive: true });
const scene = 'La carta delle maree',
  mark = 'Il faro sommerso',
  pageTitle = 'Il ritorno della lanterna';
const body =
  '## Il porto dorme\nI moli si allungano nella nebbia. Una **lanterna di vetro verde** illumina il passaggio verso la scogliera.\n\n> Alla terza campana, il sentiero torna sotto il mare.';
const ctx = async (vp) => browser.newContext({ baseURL: origin, viewport: vp ?? { width: 1280, height: 840 } });
const b = (p, name) => p.getByRole('button', { name, exact: true });
const heading = (p, name) => p.getByRole('heading', { name, exact: true });
const delay = (ms) => new Promise((r) => setTimeout(r, ms));
async function wait(read, reason) {
  for (let i = 0; i < 60; i++) {
    if (await read()) return;
    await delay(200);
  }
  throw Error(reason);
}
const notice = (mode, priority = 0) => ({
  mode,
  priority,
  dismissible: !mode.startsWith('forced'),
  deferrable: false,
});
async function open(context, who) {
  const api = await signIn(context, who);
  const p = await context.newPage();
  p.on('pageerror', (e) => errors.push(String(e)));
  p.setDefaultTimeout(13000);
  await p.goto('/');
  await p.getByRole('button', { name: new RegExp(campaignName) }).click();
  await p.getByRole('navigation', { name: 'Navigazione campagna' }).waitFor();
  return { api, p };
}
async function photo(p, name) {
  await p.evaluate(() => document.fonts.ready);
  await p.screenshot({ path: folder + '/' + name + '.png', animations: 'disabled' });
}
const request = async (actor, suffix, method = 'GET', body, status = 200) =>
  (await actor(path + '/narrative' + suffix, { method, body, status })).value;
try {
  const [dm, first, second, co] = await Promise.all([
    open(await ctx(), actors.dm),
    open(await ctx({ width: 820, height: 1180 }), actors.transcribed),
    open(await ctx({ width: 1180, height: 820 }), actors.guided),
    open(await ctx(), actors.secondDm),
  ]);
  const pg = first.p,
    dmPage = dm.p;
  const otherCtx = await ctx(),
    excluded = api(otherCtx);
  await excluded('/auth/login', { method: 'POST', body: { username: 'player-transcribe', password } });
  const everyone = await request(dm.api, '/program');
  const playerA = everyone.recipients.find((p) => p.accountId === actors.transcribed.id),
    playerB = everyone.recipients.find((p) => p.accountId === actors.guided.id);
  const targets = [playerA, playerB].map(({ accountId, characterId }) => ({ accountId, characterId }));
  assert.ok(targets.every((t) => t.characterId));
  const epoch = everyone.membershipEpoch;
  async function save(title, assetIds = [], text = body, kind = 'markdown') {
    return request(dm.api, '/library', 'POST', {
      commandId: randomUUID(),
      protocolVersion: 1,
      expectedMembershipEpoch: epoch,
      content: { kind, title, markdown: text, assetIds, references: [] },
    });
  }
  async function publish(doc, which, mode, priority = 0) {
    const { programRevision } = await request(dm.api, '/program');
    return request(dm.api, '/program', 'POST', {
      commandId: randomUUID(),
      protocolVersion: 1,
      expectedMembershipEpoch: epoch,
      expectedProgramRevision: programRevision,
      documentId: doc.id,
      revision: doc.revision,
      source: 'draft',
      all: false,
      recipients: which,
      notice: notice(mode, priority),
    });
  }
  async function stop(pub) {
    const { programRevision } = await request(dm.api, '/program');
    await request(dm.api, '/program/' + pub.id, 'PUT', {
      commandId: randomUUID(),
      protocolVersion: 1,
      expectedMembershipEpoch: epoch,
      expectedProgramRevision: programRevision,
      action: 'end',
      recipients: [targets[0]],
    });
  }
  async function roll(title, mode = 'forced_dialog', priority = 0) {
    return request(dm.api, '/rolls', 'POST', {
      commandId: randomUUID(),
      protocolVersion: 1,
      expectedMembershipEpoch: epoch,
      recipients: [playerA.characterId],
      kind: 'skill',
      stat: 'skill.perception',
      label: title,
      instructions: 'Lancia il dado al tavolo e registra il totale con i tuoi modificatori.',
      mode: 'advantage',
      dc: 19,
      publicDc: false,
      deadline: null,
      adjustment: 1,
      notice: notice(mode, priority),
    });
  }
  // Retire only pending entities from prior QA runs of this script.
  for (const row of (await request(dm.api, '/rolls?pending=true')).items.filter((r) =>
    r.label.includes('· prova UI'),
  )) {
    for (const recipient of row.recipients.filter((p) => p.status === 'pending'))
      await request(dm.api, '/rolls/' + row.id + '/' + recipient.characterId, 'PUT', {
        commandId: randomUUID(),
        protocolVersion: 1,
        expectedMembershipEpoch: epoch,
        expectedRevision: recipient.revision,
        action: 'cancel',
      });
  }
  const previous = (await request(first.api, '/program')).current;
  if (previous?.notice.mode === 'forced_live' && ![scene, mark, pageTitle].includes(previous.content.title))
    throw Error(
      'The local fixture already has an unrelated forced presentation. Restore the dedicated QA database.',
    );
  const asset = (
    await dm.api(path + '/assets', {
      method: 'POST',
      status: 201,
      body: {
        name: 'Carta delle correnti.webp',
        mediaType: 'image/webp',
        content: source.toString('base64'),
        audience: 'private',
      },
    })
  ).value;
  const doc = await save(scene, [asset.id]),
    doc2 = await save(mark, [], 'Una luce azzurra pulsa sotto il molo.'),
    doc3 = await save(pageTitle, [], 'La marea solleva la grata. La lanterna è tornata.');
  const pub = await publish(doc, targets, 'normal');
  await b(pg, 'Live').click();
  await heading(pg, scene).waitFor();
  await pg.locator('.n-document img').first().waitFor();
  assert.ok(
    await pg
      .locator('.n-document img')
      .first()
      .evaluate((img) => img.complete && img.naturalWidth > 0),
  );
  await b(second.p, 'RTDungeon').click();
  await heading(second.p, scene).waitFor();
  await b(dmPage, 'RTDungeon').click();
  await heading(dmPage, 'Nuovo contenuto').waitFor();
  const das = await request(dm.api, '/publications/' + pub.id);
  assert.equal(das.recipients.length, 2);
  await wait(
    async () => (await request(co.api, '/publications/' + pub.id)).recipients.every((r) => r.receipt.readAt),
    'both read receipts',
  );
  const other = await excluded('/auth/me', { status: [200, 401] });
  assert.equal(other.status, 200, 'excluded QA fixture login');
  assert.equal((await request(excluded, '/inventory/' + pub.id, 'GET', undefined, 404)).error.code, 'not_found');
  const denied = await otherCtx.request.get('/api/v1' + path + '/assets/' + asset.id + '/content');
  assert.equal(denied.status(), 404);
  assert.ok(!(await request(excluded, '/inventory')).items.some((p) => p.id === pub.id));
  checks.push(
    'A: due destinatari hanno letto il documento e aperto l’immagine privata. Il terzo riceve 404, senza metadati in inventario.',
  );
  await pg.evaluate(() => window.grimoriaAppearance.setTheme('light'));
  await photo(pg, 'A-player-live-celestia-tablet');
  await b(pg, 'RTDungeon').click();
  await b(pg, 'Inventario').click();
  await pg.getByRole('searchbox', { name: 'Cerca', exact: true }).fill(scene);
  await b(pg, 'Scheda').click();
  await pg.getByRole('tab', { name: 'Magia' }).click();
  await pg.getByRole('tab', { name: 'Magia', selected: true }).waitFor();
  const request1 = await roll('Ascoltare la risacca · prova UI', 'silent');
  const solo = await publish(doc2, [targets[0]], 'normal');
  assert.equal((await request(second.api, '/program')).current.id, pub.id);
  assert.equal((await request(first.api, '/program')).current.id, solo.id);
  assert.ok((await request(first.api, '/rolls?pending=true')).items.some((r) => r.id === request1.id));
  assert.equal(Object.hasOwn(await request(first.api, '/rolls/' + request1.id), 'dc'), false);
  assert.equal((await request(co.api, '/rolls/' + request1.id)).recipients[0].readAt, null);
  checks.push(
    'B/C: sostituzione per Iria soltanto. Ada conserva il primo Program. Percezione resta pendente e la CD segreta non compare nella risposta al giocatore.',
  );
  await b(pg, 'Live').click();
  await heading(pg, mark).waitFor();
  let panel = pg.locator('.n-roll').filter({ has: heading(pg, 'Ascoltare la risacca · prova UI') });
  await wait(
    async () => !!(await request(co.api, '/rolls/' + request1.id)).recipients[0].readAt,
    'visible physical request has read receipt',
  );
  await b(panel, 'Inserisci totale').click();
  await b(panel, '2').click();
  await b(panel, '1').click();
  await b(panel, 'Invia totale').click();
  await wait(
    async () => (await request(co.api, '/rolls/' + request1.id)).recipients[0].total === 21,
    'co-DM sees total',
  );
  await b(pg, 'Scheda').click();
  await pg.getByRole('tab', { name: 'Magia' }).click();
  const tab = pg.getByRole('tab', { name: 'Magia', selected: true });
  await tab.focus();
  await pg.evaluate(() => scrollTo(0, 200));
  const origY = await pg.evaluate(() => scrollY);
  const low = await roll('Seguire il richiamo · prova UI', 'forced_dialog', 2);
  await heading(pg, 'Seguire il richiamo · prova UI').waitFor();
  const modal = pg.getByRole('dialog', { name: 'Richiesta di tiro' });
  await b(modal, 'Inserisci totale').click();
  await b(modal, 'Cambia segno').click();
  await b(modal, '5').click();
  const high = await roll('Scorgere la lanterna · prova UI', 'forced_dialog', 9);
  await heading(pg, 'Scorgere la lanterna · prova UI').waitFor();
  await b(modal, 'Inserisci totale').click();
  await b(modal, '1').click();
  await b(modal, '7').click();
  await photo(pg, 'D-forced-dialog-signed-keypad');
  await b(modal, 'Invia totale').click();
  await heading(pg, 'Seguire il richiamo · prova UI').waitFor();
  assert.equal(await modal.getByRole('textbox').inputValue(), '-5');
  await b(modal, 'Invia totale').click();
  await modal.waitFor({ state: 'detached' });
  await tab.waitFor();
  assert.equal((await request(dm.api, '/rolls/' + low.id)).recipients[0].total, -5);
  assert.equal((await request(dm.api, '/rolls/' + high.id)).recipients[0].total, 17);
  assert.ok(Math.abs((await pg.evaluate(() => scrollY)) - origY) < 5, 'return scroll after queue');
  checks.push(
    'D: due richieste forzate, priorità 9 prima di 2, totale −5 conservato e confermato una volta. Ritorno a Magia e al precedente scorrimento.',
  );
  await pg.getByRole('button', { name: /Effetti attivi/ }).click();
  await pg.locator('.effects-drawer[open]').waitFor();
  const beforeEffects = await pg.evaluate(() => scrollY);
  await publish(doc, [targets[0]], 'forced_live', 12);
  const live = pg.getByRole('dialog', { name: 'Live' });
  await live.getByRole('heading', { name: scene }).waitFor();
  assert.equal(await pg.locator('.effects-drawer[open]').count(), 0);
  const forced2 = await publish(doc3, [targets[0]], 'forced_live', 12);
  await live.getByRole('heading', { name: pageTitle }).waitFor();
  await photo(pg, 'E-forced-live-replacement');
  await pg.context().setOffline(true);
  await pg.getByRole('navigation', { name: 'Navigazione campagna' }).waitFor({ state: 'hidden' });
  await pg.context().setOffline(false);
  await live.getByRole('heading', { name: pageTitle }).waitFor();
  await stop(forced2);
  await live.waitFor({ state: 'detached' });
  await tab.waitFor();
  assert.ok(Math.abs((await pg.evaluate(() => scrollY)) - beforeEffects) < 8, 'return scroll after replacement');
  checks.push(
    'E: Forced Live chiude Effetti, aggiorna il Program durante la presentazione e, dopo Termina, restituisce Magia e lo scorrimento originale.',
  );
  await b(pg, 'RTDungeon').click();
  await b(pg, 'Inventario').click();
  const history = pg.locator('details.n-roll-history');
  assert.equal(await history.locator('.n-roll').count(), 0);
  await history.locator('summary').click();
  await history.getByText('Risposta registrata · Totale -5', { exact: true }).first().waitFor();
  assert.equal(await history.getByText(/Esito suggerito/).count(), 0);
  checks.push(
    'Tiri comunicati apre su richiesta lo storico personale. Il totale −5 è consultabile senza l’esito suggerito.',
  );
  await b(pg, 'Chat').click();
  const chatInput = pg.getByRole('textbox', { name: 'Messaggio privato' });
  await chatInput.fill('Il taccuino è ancora aperto.');
  await pg.context().setOffline(true);
  await pg.getByRole('navigation', { name: 'Navigazione campagna' }).waitFor({ state: 'hidden' });
  await pg.context().setOffline(false);
  await chatInput.waitFor();
  assert.equal(await chatInput.inputValue(), 'Il taccuino è ancora aperto.');
  checks.push(
    'Riconnessione reale con rete interrotta: la Chat torna sulla conversazione autorizzata con il testo non inviato.',
  );
  await b(dmPage, 'Diretta').click();
  await dmPage.getByRole('textbox', { name: 'Titolo', exact: true }).fill('Registro del guardiano');
  await dmPage.getByLabel('Testo', { exact: true }).fill('Sotto la terza arcata si legge il nome del battello.');
  await dmPage.getByLabel(playerA.name, { exact: true }).check();
  await photo(dmPage, 'DM-diretta-shadowfell-desktop');
  await dmPage.context().setOffline(true);
  await dmPage.getByRole('navigation', { name: 'Navigazione campagna' }).waitFor({ state: 'hidden' });
  await dmPage.context().setOffline(false);
  await dmPage.getByRole('textbox', { name: 'Titolo', exact: true }).waitFor();
  assert.equal(
    await dmPage.getByRole('textbox', { name: 'Titolo', exact: true }).inputValue(),
    'Registro del guardiano',
  );
  checks.push('Bozza DM ancora presente dopo disconnessione e nuova autorizzazione.');
  await dmPage.setViewportSize({ width: 820, height: 1180 });
  await dmPage.evaluate(() => window.grimoriaAppearance.setTheme('light'));
  await photo(dmPage, 'DM-diretta-celestia-tablet');
  for (const [width, height] of [
    [320, 820],
    [360, 800],
    [820, 1180],
    [1280, 840],
  ]) {
    await dmPage.setViewportSize({ width, height });
    await delay(150);
    assert.ok(
      await dmPage.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
      'DM overflow ' + width,
    );
  }
  await second.p.setViewportSize({ width: 360, height: 800 });
  await b(second.p, 'Live').click();
  await heading(second.p, scene).waitFor();
  const phoneNav = second.p.getByRole('navigation', { name: 'Navigazione campagna' });
  assert.equal(await phoneNav.getByRole('button').count(), 4);
  for (const dest of await phoneNav.getByRole('button').all()) {
    const rect = await dest.boundingBox();
    assert.ok(
      rect && rect.height >= 44 && rect.x >= 0 && rect.x + rect.width <= 361,
      'reachable phone destination',
    );
  }
  assert.ok(await second.p.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await photo(second.p, 'Live-telefono-360x800');
  checks.push(
    'Compositore a 320/820, 360/800, 820/1180 e 1280/840 px; Live a 360×800 con quattro azioni interamente accessibili.',
  );
  const props = [
    [
      'Patto dei sette battellieri',
      [],
      'Nessuna imbarcazione lascerà il porto prima della terza campana.',
      'text',
    ],
    ['Sigillo della corporazione', [asset.id], 'L’impronta sulla ceralacca.', 'image'],
    ['Lettera alla guardiana', [], 'Al calare del sole, raggiungi il vecchio molo di levante.', 'document'],
  ];
  for (const [title, assets, text, kind] of props) {
    const matches = await request(dm.api, '/library?q=' + encodeURIComponent(title));
    if (!matches.items.some((doc) => doc.content.title === title)) await save(title, assets, text, kind);
  }
  await b(dmPage, 'Libreria').click();
  await dmPage.locator('.n-index button').first().waitFor();
  assert.ok((await dmPage.locator('.n-index li').count()) >= 3);
  const currentTab = b(dmPage, 'Libreria');
  await dmPage.mouse.move(0, 0);
  const tabColors = (button) => [getComputedStyle(button).color, getComputedStyle(button).backgroundColor];
  const restColors = await currentTab.evaluate(tabColors);
  await currentTab.hover();
  assert.deepEqual(
    await currentTab.evaluate(tabColors),
    restColors,
    'selected tab keeps its contrast when hovered',
  );
  await photo(dmPage, 'DM-libreria-popolata');
  const playerThread = (await request(dm.api, '/chat')).items.find((t) => t.id === actors.transcribed.id);
  assert.ok(playerThread);
  async function sendAs(actor, message) {
    await b(actor.p, 'Chat').click();
    await actor.p.locator('.chat-threads').getByRole('button').filter({ hasText: playerThread.name }).click();
    const existing = (await request(actor.api, '/chat/' + actors.transcribed.id)).items.some(
      (line) => line.body === message && line.authorId === (actor === dm ? actors.dm.id : actors.secondDm.id),
    );
    if (existing) return;
    await actor.p.getByRole('textbox', { name: 'Messaggio privato' }).fill(message);
    await b(actor.p, 'Invia').click();
    await actor.p.locator('.chronicle').getByText(message, { exact: true }).last().waitFor();
  }
  const mainMessage = 'Iria, il guardiano ha lasciato una chiave tra le reti di rame.';
  const coMessage = 'Sulla chiave riconosci la stessa lanterna incisa sul molo.';
  await sendAs(dm, mainMessage);
  await b(co.p, 'RTDungeon').click();
  await sendAs(co, coMessage);
  await dmPage.locator('.chronicle').getByText(coMessage, { exact: true }).last().waitFor();
  const chat = await request(first.api, '/chat/' + actors.transcribed.id);
  for (const [body, author] of [
    [mainMessage, actors.dm.id],
    [coMessage, actors.secondDm.id],
  ]) {
    const line = chat.items.find((line) => line.body === body && line.authorId === author);
    assert.ok(line && line.authorRole === 'dm');
    await dmPage.locator('.chronicle').getByText(line.authorName, { exact: true }).last().waitFor();
  }
  await dmPage.evaluate(() => scrollTo(0, 0));
  await photo(dmPage, 'DM-chat-due-autori');
  checks.push(
    'La libreria presenta almeno tre bozze. Entrambi i Dungeon Master scrivono nello stesso thread privato, con il rispettivo nome visibile.',
  );
  // A chat reference can open an archived document without making it the Program.
  await b(pg, 'RTDungeon').click();
  await b(pg, 'Chat').click();
  const title = 'Lettera citata ' + run;
  const cited = await publish(await save(title), [targets[0]], 'silent');
  await stop(cited);
  async function sendPrivate(body, references = []) {
    return request(dm.api, '/chat/' + playerThread.id, 'POST', {
      commandId: randomUUID(), protocolVersion: 1, expectedMembershipEpoch: epoch,
      recipientJoinedAt: playerThread.recipientJoinedAt, characterId: playerA.characterId,
      body, references, assetIds: [],
    });
  }
  await sendPrivate('Riapri la lettera della guardiana.', [{ type: 'publication', publicationId: cited.id }]);
  const citation = pg.locator('.chronicle').getByRole('button', { name: title, exact: true });
  await citation.waitFor();
  const readAt = async () => (await request(first.api, '/inventory/' + cited.id)).receipt.readAt;
  assert.equal(await readAt(), null);
  await citation.click();
  const citedDialog = pg.getByRole('dialog').filter({ has: heading(pg, title) });
  await citedDialog.waitFor();
  await wait(readAt, 'Apertura del documento citato');
  const behind = 'Messaggio dietro la lettera ' + run;
  await sendPrivate(behind);
  await pg.locator('.chronicle').getByText(behind, { exact: true }).waitFor({ state: 'attached' });
  assert.ok((await request(first.api, '/chat')).items[0].unread >= 1);
  await b(citedDialog, 'Chiudi').click();
  await pg.locator('.chronicle').getByText(behind, { exact: true }).scrollIntoViewIfNeeded();
  await wait(async () => (await request(first.api, '/chat')).items[0].unread === 0, 'Lettura dopo chiusura');
  checks.push('Aprire la lettera citata dalla chat registra la lettura. Il messaggio arrivato sotto il dialogo rimane da leggere fino alla sua chiusura.');
  assert.deepEqual(errors, []);
  await writeFile(folder + '/esito.json', JSON.stringify({ run, checks, errors }, null, 2));
  console.log(checks.join('\n'));
} catch (err) {
  console.error(checks, errors);
  throw err;
} finally {
  await browser.close();
}
