import assert from 'node:assert/strict';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createServer } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

const { chromium } = await import(process.env.GRIMORIA_PLAYWRIGHT
  ? pathToFileURL(process.env.GRIMORIA_PLAYWRIGHT).href : '../builder/node_modules/playwright-core/index.mjs');
const root = fileURLToPath(new URL('../../apps/web/', import.meta.url));
const harness = {
  name: 'rest-panel-test',
  configureServer(server) {
    server.middlewares.use('/panel', (_req, res) => {
      res.setHeader('content-type','text/html');
      res.end('<main></main><script type="module" src="/rest-test.js"></script>');
    });
  },
  resolveId(id) { if (id === '/rest-test.js') return id; },
  load(id) {
    if (id !== '/rest-test.js') return;
    return `
      import {mount} from 'svelte';
      import {fromStore,writable} from 'svelte/store';
      import DeclareRest from '/src/game/rest/DeclareRest.svelte';
      import CharacterRestPanel from '/src/game/rest/CharacterRestPanel.svelte';
      const target = document.querySelector('main');
      const props = {campaignId:'c',revision:1,onUpdate(){}};
      if (location.search === '?dm') mount(DeclareRest,{target,props});
      else {
        const full = fromStore(writable(true));
        mount(CharacterRestPanel,{target,props:{...props, characterId:'a',resources:[],sourceLabel:()=>'',
          get inspirationFull() { return full.current; },
          onManageInspiration(resume) {
            const discard = document.createElement('button');
            discard.textContent = 'Scarta eccedenza';
            discard.onclick = () => {full.current = false; discard.remove(); resume();};
            target.append(discard);
          },
        }});
      }
    `;
  },
};
const vite = await createServer({root,configFile:false,plugins:[harness,svelte()],server:{port:0,host:'127.0.0.1'},logLevel:'error'});
let browser;
try {
  await vite.listen();
  browser = await chromium.launch({executablePath:process.env.GRIMORIA_QA_CHROMIUM});
  const page = await browser.newPage({viewport:{width:820,height:1180}});
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  page.setDefaultTimeout(7500);
  const roster = {sessionId:'s',membershipEpoch:'e',attestations:{short:['Durata verificata.'],long:[]},participants:[
    {characterId:'a',revision:2,name:'Mira',short:[],long:[]},
    {characterId:'b',revision:4,name:'Urso',short:[{code:'hp',canOverride:true,message:'Servono PF.'}],long:[]},
  ]};
  const declarations = [];
  await page.route('**/campaigns/c/rests', async route => {
    if (route.request().method() === 'GET') return route.fulfill({json:roster});
    declarations.push(route.request().postDataJSON());
    if (declarations.length === 1) {
      roster.participants[0].revision++;
      return route.fulfill({status:503,json:{error:{code:'unavailable'}}});
    }
    await route.fulfill({json:{restId:'r',participants:declarations[0].participants}});
  });
  const button = name => page.getByRole('button',{name,exact:true});
  await page.goto(vite.resolvedUrls.local[0] + 'panel?dm');
  await button('Seleziona tutti').click();
  await page.getByLabel('Confermo i requisiti del riposo').check();
  assert.ok(await button('Dichiara riposo').isDisabled());
  await page.getByLabel('Motivo della deroga per Urso').fill('Deroga al tavolo');
  await button('Dichiara riposo').click();
  await page.getByRole('alert').waitFor();
  await button('Dichiara riposo').click();
  await page.getByText('Riposo breve dichiarato per 2 personaggi.').waitFor();
  assert.deepEqual(declarations[0],declarations[1]);
  assert.equal(declarations[0].participants[1].overrideReason,'Deroga al tavolo');

  const pending = {kind:'short',restId:'r',declaredAt:'2026-01-02T18:00:00Z',changes:{before:{resources:[]},after:{resources:[]}},
    choices:[{id:'choice',canResolve:true,canSkip:true,choice:{kind:'spendHitDice',constitutionModifier:2,
      dice:[{resourceId:'die',faces:8,current:2,maximum:3}]}}]};
  const ref = entryId => ({entryId,packId:'test',packVersion:'1',revision:1});
  const spell = name => ({name,reference:ref(name),spellLevel:1});
  const preparation = {id:'prep',canResolve:true,canSkip:true,choice:{kind:'prepareSpells',classes:[
    {class:ref('mage'),name:'Maga',capacity:1,limit:1,prepared:[spell('Velo')],candidates:[spell('Velo'),spell('Luce')],
      alwaysPrepared:[spell('Scudo')]},
  ]}};
  const view = {revision:4,sessionId:'s',membershipEpoch:'e',pending:[pending]};
  let choice;
  await page.route('**/characters/a/rests', route => route.fulfill({json:view}));
  await page.route('**/rests/r/choices', async route => {
    choice = route.request().postDataJSON();
    pending.choices = [];
    await route.fulfill({json:{restId:'r',revision:5,pendingChoices:0}});
  });
  await page.goto(vite.resolvedUrls.local[0] + 'panel');
  await button('Riepilogo del riposo').click();
  await page.keyboard.press('Escape');
  await page.reload();
  await button('Riepilogo del riposo').click();
  await page.getByLabel(/d8 ·/).fill('9');
  assert.ok(await button('Conferma scelta').isDisabled());
  await page.getByLabel(/d8 ·/).fill('5 8');
  await button('Conferma scelta').click();
  await page.getByText('Riposo completato.').waitFor();
  assert.deepEqual(choice.resolution,{kind:'spendHitDice',rolls:[{resourceId:'die',result:5},{resourceId:'die',result:8}]});
  assert.equal(choice.expectedRevision,4);
  pending.choices = [preparation];
  await page.reload();
  await button('Riepilogo del riposo').click();
  await page.getByText('Sempre preparati · Scudo').waitFor();
  await page.getByRole('checkbox',{name:/Luce/}).check();
  assert.ok(await button('Salva preparazione').isDisabled());
  await page.getByRole('checkbox',{name:/Velo/}).uncheck();
  await button('Salva preparazione').click();
  await page.getByText('Riposo completato.').waitFor();
  assert.deepEqual(choice.resolution,{kind:'prepareSpells',changes:[{class:ref('mage'),prepared:[ref('Luce')]}]});
  pending.kind = 'long';
  const transferable = {id:'training',canResolve:true,canSkip:true,choice:{kind:'replaceRestProficiency',plan:{
    source:ref('versatility'),group:'training',name:'Versatilità nelle competenze',
    current:{reference:ref('perception'),name:'Percezione',category:'skill'},
    candidates:[
      {reference:ref('athletics'),name:'Atletica',category:'skill'},
      {reference:ref('chime-kit'),name:'Attrezzi per campane',category:'tool'},
    ],
  }}};
  for (const replace of [false, true]) {
    pending.choices = [transferable];
    await page.reload();
    await button('Riepilogo del riposo').click();
    await page.getByText('Percezione', {exact:true}).waitFor();
    assert.ok(await button('Sostituisci competenza').isDisabled());
    if (replace) {
      const field = page.getByLabel('Scegli una nuova competenza');
      await field.locator('optgroup[label="Strumenti"]').waitFor({state:'attached'});
      await field.selectOption({label:'Attrezzi per campane'});
      await button('Sostituisci competenza').click();
    } else await button('Mantieni competenza').click();
    await page.getByText('Riposo completato.').waitFor();
    assert.deepEqual(choice.resolution, replace
      ? {kind:'replaceRestProficiency',selected:ref('chime-kit')}
      : {kind:'skip'});
  }
  pending.kind = 'short';
  pending.choices = [{id:'hidden',choice:null,canResolve:false,canSkip:true}];
  await page.reload();
  await button('Riepilogo del riposo').click();
  await page.getByText('Scelta non più disponibile.').waitFor();
  await button('Salta').click();
  await page.getByText('Riposo completato.').waitFor();
  assert.deepEqual(choice.resolution,{kind:'skip'});
  for (const [offer, expected] of [
    [{kind:'meditateForKi',resourceId:'ki',amount:3,source:ref('ki')},{kind:'meditateForKi'}],
    [{kind:'recoverSorceryPoints',resourceId:'p',limit:2,source:ref('p')},{kind:'recoverSorceryPoints',amount:2}],
  ]) {
    pending.choices = [{id:'rest-feature',choice:offer,canResolve:true,canSkip:true}];
    await page.reload();
    await button('Riepilogo del riposo').click();
    if (offer.kind === 'meditateForKi') await button('Ho meditato almeno 30 minuti').click();
    else {
      await page.getByLabel('Punti Stregoneria da recuperare').fill('3');
      assert.ok(await button('Conferma scelta').isDisabled());
      await page.getByLabel('Punti Stregoneria da recuperare').fill('2');
      await button('Conferma scelta').click();
    }
    await page.getByText('Riposo completato.').waitFor();
    assert.deepEqual(choice.resolution,expected);
  }
  pending.choices = [{id:'grant',choice:{kind:'grantResourceful',source:ref('intraprendente')},canResolve:true,canSkip:true}];
  await page.reload();
  await button('Riepilogo del riposo').click();
  assert.ok(await button('Registra la concessione').isDisabled());
  await button('Gestisci Ispirazione eroica').click();
  assert.equal(await page.getByRole('dialog').count(),0);
  await button('Scarta eccedenza').click();
  await button('Registra la concessione').click();
  await page.getByText('Riposo completato.').waitFor();
  assert.deepEqual(choice.resolution,{kind:'grantResourceful'});
  assert.deepEqual(errors,[]);
} finally { await browser?.close(); await vite.close(); }
console.log('Riposi verificati in Chromium con deroga, retry, dadi fisici, rientro, preparazione, sostituzione delle competenze, salto, Ki, Punti Stregoneria e Ispirazione in eccedenza.');
