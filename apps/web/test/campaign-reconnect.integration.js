import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { pathToFileURL } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

// Use a fresh, uninitialized instance. The optional restart callback restarts
// the real server while Chromium keeps the same document, cookies and network.
export async function runCampaignReconnect(browser, baseURL, setupToken, { restart } = {}) {
  const owner = await browser.newContext({ baseURL });
  const reader = await browser.newContext({ baseURL, serviceWorkers: 'block' });
  const page = await reader.newPage();
  const ownerPage = await owner.newPage();
  const api = async (view, path, method, status, data) => {
    const reply = await view.evaluate(async ({ path, method, data }) => {
      const result = await fetch('/api/v1' + path, {
        method,
        ...(data === undefined ? {} : { headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(data) }),
      });
      return { status: result.status, value: result.status === 204 ? undefined : await result.json() };
    }, { path, method, data });
    assert.equal(reply.status, status, method + ' ' + path);
    return reply.value;
  };
  const nav = page.getByRole('navigation', { name: 'Navigazione campagna' });
  const password = 'Synthetic reconnection check 257!';
  let gate;
  const syncs = [];
  function record(payload) {
    for (const packet of String(payload).split('\x1e')) {
      const start = packet.indexOf('[');
      if (start < 0) continue;
      let contents;
      try { contents = JSON.parse(packet.slice(start)); } catch { continue; }
      for (const value of contents) {
        const sync = value?.data?.sync ?? value?.sync;
        if (sync) syncs.push({ mode: sync.mode, kinds: sync.events.map(event => event.kind) });
      }
    }
  }
  async function waitForSync(predicate) {
    const deadline = Date.now() + 10000;
    while (!syncs.some(predicate) && Date.now() < deadline) await delay(50);
    assert.ok(syncs.some(predicate), 'Expected subscription replay: ' + JSON.stringify(syncs));
  }
  try {
    page.setDefaultTimeout(10000);
    await Promise.all([page.goto('/'), ownerPage.goto('/')]);
    await api(ownerPage, '/setup', 'POST', 201, { token: setupToken, username: 'bridge-owner', name: 'Owner sintetico', password });
    const registration = await api(ownerPage, '/admin/invites', 'POST', 201, { maxUses: 1, expiresInHours: 1 });
    const player = await api(page, '/auth/register', 'POST', 201, { token: registration.token, username: 'bridge-reader', name: 'Giocatore sintetico', password });
    const table = await api(ownerPage, '/campaigns', 'POST', 201, { name: 'Campagna della Lanterna' });
    const scope = '/campaigns/' + table.id;
    const invitation = await api(ownerPage, scope + '/invites', 'POST', 201, { role: 'player', maxUses: 1, expiresInHours: 1 });
    await api(page, '/campaign-invites/accept', 'POST', 200, { token: invitation.token });
    const other = await api(page, '/campaigns', 'POST', 201, { name: 'Campagna delle Dune' });
    const session = await api(ownerPage, scope + '/sessions', 'POST', 200, {});

    page.on('websocket', socket => {
      if (new URL(socket.url()).pathname === '/socket.io/') socket.on('framereceived', ({ payload }) => record(payload));
    });
    page.on('response', async reply => {
      if (new URL(reply.url()).pathname === '/socket.io/' && reply.status() === 200) {
        try { record(await reply.text()); } catch { /* Response discarded by a closing transport. */ }
      }
    });
    await page.route('**/socket.io/**', async route => {
      if (gate && !new URL(route.request().url()).searchParams.has('sid')) await gate.promise;
      await route.continue().catch(() => {});
    });
    await page.addInitScript(() => {
      const Native = window.WebSocket;
      window.WebSocket = class extends Native {
        send(packet) {
          super.send(packet);
          // Engine.IO sends 5 when it has finished upgrading from polling.
          if (packet === '5' && new URL(this.url).pathname === '/socket.io/') window.campaignTestSocket = this;
        }
      };
    });
    await page.goto('/');
    await page.getByRole('button', { name: new RegExp(table.name) }).click();
    await nav.getByRole('button', { name: 'Scheda', exact: true }).click();
    await waitForSync(event => event.mode === 'snapshot');
    const pageIdentity = await page.evaluate(() => (window.campaignTestPage = Math.random()));

    async function disconnect(whileDisconnected) {
      await page.waitForFunction(() => window.campaignTestSocket?.readyState === WebSocket.OPEN);
      gate = Promise.withResolvers();
      syncs.length = 0;
      try {
        if (restart) await restart();
        else await page.evaluate(() => window.campaignTestSocket.close());
        await nav.waitFor({ state: 'hidden' });
        await whileDisconnected?.();
      } finally {
        gate.resolve();
        gate = undefined;
      }
    }
    for (const changed of [false, true]) {
      await disconnect(changed ? async () => {
        const sent = await api(ownerPage, scope + '/sessions/' + session.id + '/commands', 'POST', 200, {
          protocolVersion: 1, type: 'notification.send', commandId: randomUUID(), expectedRevision: null,
          payload: { recipientId: player.id, message: 'Notifica sintetica durante la riconnessione' },
        });
        assert.equal(sent.status, 'applied');
      } : undefined);
      await waitForSync(event => event.mode === 'replay' &&
        (changed ? event.kinds.length === 1 && event.kinds[0] === 'notifications.changed' : event.kinds.length === 0));
      await nav.getByRole('button', { name: 'Scheda', exact: true }).waitFor();
      await page.getByRole('heading', { name: 'I tuoi personaggi' }).waitFor();
      assert.equal(await page.evaluate(() => window.campaignTestPage), pageIdentity);
      console.log('PASS restored the open campaign with ' + (changed ? 'a notifications-only' : 'an empty') + ' replay');
    }
    await disconnect(async () => { await api(ownerPage, scope + '/members/' + player.id, 'DELETE', 204); });
    await page.getByRole('heading', { name: 'Campagne', exact: true }).waitFor();
    await page.getByRole('button', { name: new RegExp(other.name) }).waitFor();
    assert.equal(await page.getByRole('button', { name: new RegExp(table.name) }).count(), 0);
    assert.equal(await page.evaluate(() => window.campaignTestPage), pageIdentity);
    console.log('PASS a revoked member sees only the remaining campaign after reconnecting');
  } finally {
    gate?.resolve();
    await Promise.all([reader.close(), owner.close()]);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { chromium } = await import(process.env.QA_PLAYWRIGHT_MODULE || 'playwright');
  const browser = await chromium.launch({ executablePath: process.env.QA_CHROMIUM });
  try {
    await runCampaignReconnect(browser, process.env.QA_BASE_URL, process.env.QA_SETUP_TOKEN);
  } finally {
    await browser.close();
  }
}
