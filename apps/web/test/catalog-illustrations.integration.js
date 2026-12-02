import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';

// Run against a served Grimoria build. Playwright intercepts API calls with synthetic responses.
const campaign = {
  id: 'illustration-qa', name: 'Campagna di prova', role: 'player', isOwner: false, liveSession: null,
  capabilities: { invitePlayers: false, inviteDungeonMasters: false, revokeMembers: false, manageLiveSession: false },
};
const campaignPath = `/api/v1/campaigns/${campaign.id}`;
const catalogPath = `${campaignPath}/catalog`;
const entryId = 'lore.synthetic.with-art';
const entryPath = `${catalogPath}/entries/${entryId}`;
const illustrationPath = index => `${entryPath}/illustrations/${index}?releaseId=r0&revision=1`;
const art = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC', 'base64');
const entry = {
  id: entryId, name: 'Tavolette di prova', description: 'Didascalia riservata della voce',
  kind: 'lore', source: 'synthetic', sourceName: 'Raccolta di prova', edition: 'system', family: 'synthetic',
  packId: 's0', version: '1.0.0', releaseId: 'r0', revision: 1, language: 'it',
  relations: [], data: {}, visibility: 'dm',
  illustrations: [
    { alt: 'Prima illustrazione riservata', language: 'it', url: illustrationPath(0) },
    { alt: 'Seconda illustrazione riservata', language: 'it', url: illustrationPath(1) },
  ],
};

async function testDenial(browser, baseURL, status, stillAuthorized) {
  const page = await browser.newPage({ baseURL, viewport: { width: 320, height: 900 }, serviceWorkers: 'block' });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  const allowImageDenial = Promise.withResolvers();
  const allowRevalidation = Promise.withResolvers();
  try {
    await page.addInitScript(() => {
      const create = URL.createObjectURL;
      const revoke = URL.revokeObjectURL;
      window.testImageUrls = new Set();
      URL.createObjectURL = (blob) => {
        const url = create.call(URL, blob);
        if (blob.type.startsWith('image/')) window.testImageUrls.add(url);
        return url;
      };
      URL.revokeObjectURL = (url) => {
        window.testImageUrls.delete(url);
        return revoke.call(URL, url);
      };

      // Start each lazy image explicitly to control the order of the authorization responses.
      window.observedIllustrations = [];
      window.IntersectionObserver = class {
        constructor(callback) { this.callback = callback; }
        observe(target) { window.observedIllustrations.push(() => this.callback([{ target, isIntersecting: true }])); }
        disconnect() {}
      };
      window.startIllustration = index => window.observedIllustrations[index]();
    });

    let detailReads = 0;
    let deniedImageReads = 0;
    let denyAccess = false;
    await page.route('**/socket.io/**', () => {});
    await page.route('**/api/v1/**', async (route) => {
      const { pathname, search } = new URL(route.request().url());
      if (pathname === `${catalogPath}/search`) {
        const items = denyAccess && !stillAuthorized ? [] : [entry];
        return route.fulfill({ json: { items, total: items.length, facets: { sources: [], kinds: [] } } });
      }
      if (pathname === entryPath) {
        detailReads += 1;
        if (detailReads > 1) {
          await allowRevalidation.promise;
          if (!stillAuthorized) return route.fulfill({ status, json: { error: { code: 'denied' } } });
        }
        return route.fulfill({ json: entry });
      }
      if (pathname + search === illustrationPath(0)) {
        return route.fulfill({ body: art, contentType: 'image/png' });
      }
      if (pathname + search === illustrationPath(1)) {
        deniedImageReads += 1;
        await allowImageDenial.promise;
        denyAccess = true;
        return route.fulfill({ status });
      }

      const response = {
        '/api/v1/setup': { required: false },
        '/api/v1/status': { protocolVersion: 1, correlationId: 'qa', release: { version: '0.3.0', revision: 'qa' } },
        '/api/v1/auth/me': { id: 'player', username: 'qa-player', name: 'Giocatore di prova', role: 'member' },
        '/api/v1/settings/me': { density: null, effectiveDensity: 'comfortable' },
        '/api/v1/campaigns': { campaigns: [campaign] },
        [campaignPath]: campaign,
        [`${campaignPath}/people`]: { viewerAccountId: 'player', activeCharacterId: null, people: [] },
        [`${campaignPath}/characters`]: { characters: [] },
        [`${campaignPath}/modules`]: { modules: [{ page: 'compendium', available: true }] },
        [`${catalogPath}/language`]: { language: 'it' },
      }[pathname];
      return route.fulfill(response ? { json: response } : { status: 404, json: { error: { code: 'unknown' } } });
    });

    await page.goto('/');
    await page.getByRole('button', { name: /Campagna di prova/u }).click();
    await page.getByText('Non ci sono ancora personaggi.', { exact: true }).waitFor();
    await page.locator('summary').filter({ hasText: /^Altre sezioni$/u }).press('Enter');
    await page.getByRole('navigation', { name: 'Altre sezioni della campagna' })
      .getByRole('button', { name: 'Compendium', exact: true }).press('Enter');
    await page.getByRole('button', { name: /Tavolette di prova/u }).press('Enter');
    const detailHeading = page.getByRole('heading', { name: entry.name, exact: true });
    const firstImage = page.getByRole('img', { name: entry.illustrations[0].alt, exact: true });
    await detailHeading.waitFor();
    await page.waitForFunction(() => window.observedIllustrations.length === 2);
    await page.evaluate(() => window.startIllustration(0));
    await firstImage.waitFor();
    assert.equal(await page.evaluate(() => window.testImageUrls.size), 1);

    const imageRequest = page.waitForRequest(request => new URL(request.url()).pathname === `${entryPath}/illustrations/1`);
    await page.evaluate(() => window.startIllustration(1));
    await imageRequest;
    const retry = page.waitForRequest(request => new URL(request.url()).pathname === entryPath);
    allowImageDenial.resolve();
    await retry;
    await detailHeading.waitFor({ state: 'detached' });
    assert.equal(await page.locator('article img').count(), 0);
    assert.equal(await page.evaluate(() => window.testImageUrls.size), 0);
    for (const { alt } of entry.illustrations) assert.equal(await page.getByText(alt, { exact: true }).count(), 0);
    assert.equal(await page.getByText(entry.description, { exact: true }).count(), 0);

    allowRevalidation.resolve();
    if (stillAuthorized) {
      await page.getByText('Illustrazione non disponibile.', { exact: true }).waitFor();
      assert.equal(await page.getByText(entry.illustrations[1].alt, { exact: true }).count(), 0);
      assert.equal(await page.getByRole('button', { name: 'Riprova', exact: true }).count(), 0);
      await page.waitForFunction(() => window.observedIllustrations.length === 3);
      await page.evaluate(() => window.startIllustration(2));
      await firstImage.waitFor();
    } else {
      await page.getByRole('article', { name: 'Dettaglio della voce' }).getByRole('alert').waitFor();
      assert.equal(await detailHeading.count(), 0);
      assert.equal(await firstImage.count(), 0);
      await page.getByRole('button', { name: 'Torna ai risultati', exact: false }).press('Enter');
      await page.getByText('Nessuna voce trovata.', { exact: true }).waitFor();
    }

    assert.equal(deniedImageReads, 1, 'The same denied asset must not be automatically fetched again');
    assert.equal(detailReads, 2);
    assert.deepEqual(errors, []);
    console.log(`PASS illustration HTTP ${status}, entry access ${stillAuthorized ? 'retained' : 'revoked'}`);
  } finally {
    allowImageDenial.resolve();
    allowRevalidation.resolve();
    await page.close();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  assert.ok(process.env.QA_BASE_URL, 'Set QA_BASE_URL to a served Grimoria build');
  const playwright = await import(process.env.QA_PLAYWRIGHT_MODULE ?? 'playwright');
  const browser = await playwright.chromium.launch({ executablePath: process.env.QA_BROWSER_PATH });
  try {
    await testDenial(browser, process.env.QA_BASE_URL, 403, false);
    await testDenial(browser, process.env.QA_BASE_URL, 404, false);
    await testDenial(browser, process.env.QA_BASE_URL, 404, true);
  } finally {
    await browser.close();
  }
}
