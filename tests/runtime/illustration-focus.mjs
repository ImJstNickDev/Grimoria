import assert from 'node:assert/strict';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createServer } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

const { chromium } = await import(process.env.GRIMORIA_PLAYWRIGHT
  ? pathToFileURL(process.env.GRIMORIA_PLAYWRIGHT).href : '../builder/node_modules/playwright-core/index.mjs');

const harness = {
  name: 'portrait-focus-test',
  configureServer(server) {
    server.middlewares.use('/frame', (_request, res) => {
      res.setHeader('content-type', 'text/html');
      res.end('<main style="--art-width:100px;--general-art-height:100px"></main><script type="module" src="/portrait-test.js"></script>');
    });
  },
  resolveId(id) { if (id === '/portrait-test.js') return id; },
  load(id) {
    if (id !== '/portrait-test.js') return;
    return `
      import {mount} from 'svelte';
      import Editor from '/src/game/CharacterIllustration.svelte';
      mount(Editor,{target:document.querySelector('main'),props:{
        campaignId:'camp',characterId:'pc',portrait:'/portrait.png',revision:1,shortcut:0,onUpdate(){}
      }});`;
  },
};
const vite = await createServer({root:fileURLToPath(new URL('../../apps/web/', import.meta.url)),configFile:false,
  plugins:[harness,svelte()],server:{port:0,host:'127.0.0.1'},logLevel:'error'});
let browser;
try {
  await vite.listen();
  browser = await chromium.launch({executablePath:process.env.GRIMORIA_QA_CHROMIUM});
  for (const [width,height] of [[400,100],[100,400]]) {
    const page = await browser.newPage({viewport:{width:820,height:1180}});
    page.on('pageerror',error => console.error(error));
    page.setDefaultTimeout(7500);
    const content = await page.evaluate(([w,h]) => {
      const canvas = document.createElement('canvas');
      canvas.width = w;
      canvas.height = h;
      const paint = canvas.getContext('2d');
      paint.fillStyle = '#14141a';
      paint.fillRect(0,0,w,h);
      paint.fillStyle = '#ffba22';
      paint.fillRect(w*.20,h*.70,w*.10,h*.10);
      return canvas.toDataURL('image/png').split(',')[1];
    },[width,height]);
    await page.route('**/portrait.png',route => route.fulfill({contentType:'image/png',body:Buffer.from(content,'base64')}));
    const api = '**/characters/pc/illustration';
    await page.route(api,route => route.request().method() === 'GET'
      ? route.fulfill({json:{url:'/portrait.png',focalPoint:[50,50],membershipEpoch:'epoch'}})
      : route.fulfill({status:204}));
    await page.goto(vite.resolvedUrls.local[0]+'frame');
    await page.getByRole('button',{name:'Gestisci illustrazione'}).click();
    const picker = page.getByRole('button',{name:'Posiziona il punto focale'});
    const source = picker.locator('img');
    await source.evaluate(image => image.decode());
    const box = await source.boundingBox();
    assert.ok(Math.abs(box.width/box.height - width/height) < .02,'The source picker displays the whole image');
    await page.mouse.move(box.x + box.width*.5, box.y + box.height*.5);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width*.25, box.y + box.height*.75,{steps:4});
    await page.mouse.up();
    // The feature at (25%,75%) is outside a centered square crop on both extreme aspect ratios.
    const preview = page.getByRole('img',{name:'Anteprima del ritaglio'});
    assert.equal(await preview.evaluate(img => getComputedStyle(img).objectPosition),'25% 75%');
    const crop = await preview.boundingBox();
    assert.ok(Math.abs(crop.width-crop.height) < 1);
    await picker.press('ArrowRight');
    const write = page.waitForRequest(request => request.method() === 'PATCH');
    await page.getByRole('button',{name:'Conferma illustrazione'}).click();
    assert.deepEqual((await write).postDataJSON().focalPoint,[26,75]);
    await page.close();
  }
  console.log('Punto focale verificato in Chromium su panorama e ritratto con ritaglio quadrato.');
} finally {
  await browser?.close();
  await vite.close();
}
