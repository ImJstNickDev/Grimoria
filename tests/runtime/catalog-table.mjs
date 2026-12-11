import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createServer } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

const { chromium } = await import(process.env.GRIMORIA_PLAYWRIGHT
  ? pathToFileURL(process.env.GRIMORIA_PLAYWRIGHT).href : '../builder/node_modules/playwright-core/index.mjs');
const root = fileURLToPath(new URL('../../apps/web/', import.meta.url));
const pack = JSON.parse(await readFile(new URL('../../contracts/compendium/domains/table.fixture.json', import.meta.url)));
const entry = pack.entries[0];
const detail = {
  id: entry.id, kind: entry.kind, releaseId: 'c94c2511-df3f-4eb6-b6db-fd185483fd02', revision: entry.revision,
  language: 'it', canLookupPhysicalTotal: true, data: entry.data, relations: [],
};
const extraColumns = ['Percorso · Passaggio', 'Percorso · Orientamento', 'Esito · Segnale', 'Esito · Osservazioni'];
const wide = {...detail, data: {
  ...detail.data, columns: [...detail.data.columns, ...extraColumns],
  rows: detail.data.rows.map(row => ({...row, cells: [...row.cells, 'Tra i larici', 'Nord', 'Lanterna', 'Passo sicuro']})),
}};
const player = {...detail, canLookupPhysicalTotal: false, data: {...detail.data, rows: detail.data.rows.slice(0, 3)}};
const harness = {
  name: 'catalog-physical-lookup-fixture',
  configureServer(server) {
    server.middlewares.use('/table', (request, response) => {
      const variant = request.url.includes('wide') ? 'wide' : request.url.includes('player') ? 'player' : 'detail';
      response.setHeader('content-type', 'text/html');
      response.end(`<!doctype html><html lang="it" data-theme="${variant === 'wide' ? 'light' : 'dark'}">
        <meta name="viewport" content="width=device-width, initial-scale=1">
        <link rel="stylesheet" href="/design-tokens.css">
        <body><main data-variant="${variant}" style="padding:1rem"></main>
        <script type="module" src="/catalog-table-fixture.js"></script></body></html>`);
    });
  },
  resolveId(id) { if (id === '/catalog-table-fixture.js') return id; },
  load(id) {
    if (id !== '/catalog-table-fixture.js') return;
    return `
      import {mount} from 'svelte';
      import CatalogTable from '/src/catalog/CatalogTable.svelte';
      import '/src/app.css';
      import '/src/ui/shell.css';
      import '/src/catalog/catalog.css';
      const target = document.querySelector('main');
      const fixtures = ${JSON.stringify({detail, wide, player})};
      mount(CatalogTable,{target, props:{campaignId:'fixture',detail:fixtures[target.dataset.variant],language:'it'}});
    `;
  },
};

const vite = await createServer({root, configFile:false, plugins:[harness, svelte()],
  server:{port:0, host:'127.0.0.1'}, logLevel:'error'});
let browser;
try {
  await vite.listen();
  browser = await chromium.launch({executablePath:process.env.GRIMORIA_QA_CHROMIUM});
  const {port} = vite.httpServer.address();
  const url = `http://127.0.0.1:${port}/table`;
  const receipts = [];
  const errors = [];
  for (const [variant, data, width] of [['detail', detail, 1180], ['wide', wide, 390]]) {
    const page = await browser.newPage({viewport:{width,height:900}});
    page.on('pageerror', error => errors.push(error.message));
    await page.route('**/catalog/entries/**', async route => {
      const query = new URL(route.request().url()).searchParams;
      assert.equal(query.get('releaseId'), detail.releaseId);
      assert.equal(query.get('revision'), String(detail.revision));
      const total = Number(query.get('physicalTotal'));
      await route.fulfill({json:{...data, physicalLookupResult:{total,rowIndex:total === 11 ? 0 : null}}});
    });
    await page.goto(`${url}?${variant}`);
    assert.equal(await page.getByRole('columnheader').count(), data.data.columns.length);
    await page.getByText('Il tavolo verifica il totale', {exact:false}).waitFor();
    const input = page.getByLabel('Totale del tiro fisico');
    await input.fill('11');
    await page.getByRole('button', {name:'Trova esito'}).click();
    await page.getByRole('status').getByText('Esito per 11').waitFor();
    await page.getByRole('status').getByText('Sentiero settentrionale').waitFor();
    const region = page.getByRole('region', {name:'Righe della tabella'});
    const geometry = await region.evaluate(element => ({
      client:element.clientWidth, scroll:element.scrollWidth, page:document.documentElement.scrollWidth,
      theme:document.documentElement.dataset.theme,
    }));
    assert.ok(geometry.page <= width);
    if (variant === 'wide') {
      assert.ok(geometry.scroll > geometry.client);
      await region.focus();
      assert.ok(await region.evaluate(element => element === document.activeElement));
    }
    if (process.env.GRIMORIA_TABLE_EVIDENCE) {
      await mkdir(process.env.GRIMORIA_TABLE_EVIDENCE, {recursive:true});
      await page.screenshot({path:join(process.env.GRIMORIA_TABLE_EVIDENCE, `table-${variant}.png`)});
    }
    await input.fill('5');
    await page.getByRole('button', {name:'Trova esito'}).click();
    await page.getByRole('status').getByText('Nessun esito disponibile per 5.').waitFor();
    receipts.push({variant,width,...geometry,gap:5,matchedTotal:11});
    await page.close();
  }
  const restricted = await browser.newPage();
  await restricted.goto(`${url}?player`);
  assert.equal(await restricted.getByRole('row').count(), 4);
  assert.equal(await restricted.getByRole('button', {name:'Trova esito'}).count(), 0);
  assert.equal(await restricted.getByText('Passaggio riservato', {exact:true}).count(), 0);
  assert.deepEqual(errors, []);
  if (process.env.GRIMORIA_TABLE_EVIDENCE) {
    await writeFile(join(process.env.GRIMORIA_TABLE_EVIDENCE, 'browser.json'),
      JSON.stringify({chromium:browser.version(), receipts}, null, 2));
  }
  console.log(JSON.stringify({checked:receipts.length, playerProjection:true}));
} finally {
  await browser?.close();
  await vite.close();
}
