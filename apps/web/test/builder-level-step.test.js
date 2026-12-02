import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createServer } from 'vite';

let vite;
let render;
before(async () => {
  vite = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false,
    plugins: [svelte()],
    server: {middlewareMode: true, ws: false, watch: null},
  });
  ({render} = await vite.ssrLoadModule('svelte/server'));
});
after(() => vite?.close());

const reference = {packId: 'atlas', packVersion: '1.0.0', entryId: 'class.atlas.traveller', revision: 1};
const props = {
  campaignId: 'fixture',
  options: [{reference, name: 'Viandante', kind: 'class'}],
  input: {classes: [reference], choices: {}},
  evaluation: null,
  disabled: false,
  targetLevel: 12,
  multiclass: false,
  onChange() {},
  onTargetLevel() {},
  onMulticlass() {},
};

async function markup(step, extra = {}) {
  const {default: component} = await vite.ssrLoadModule(`/src/builder/steps/${step}Step.svelte`);
  return render(component, {props: {...props, ...extra}}).body.replace(/<!--.*?-->/g, '');
}

test('the level step offers all 20 levels and reopens with the saved target checked', async () => {
  const html = await markup('Level');
  const radios = html.match(/<input\b(?=[^>]*type="radio")[^>]*>/g) ?? [];
  assert.deepEqual(radios.map(radio => Number(radio.match(/value="(\d+)"/)?.[1])),
    [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20]);
  assert.deepEqual(radios.filter(radio => /\bchecked\b/.test(radio)).map(radio => radio.match(/value="(\d+)"/)?.[1]), ['12']);
});

test('class shows allocation controls without a second target level selector', async () => {
  const singleClass = await markup('Class');
  assert.doesNotMatch(singleClass, /<label\b[^>]*>Livello del personaggio<\/label>/);
  assert.match(singleClass, /Assegna i livelli rimanenti a Viandante/);
  const multiclass = await markup('Class', {multiclass: true});
  assert.match(multiclass, /Modifica la classe per livello/);
  assert.match(multiclass, /1 \/ 12 livelli assegnati/);
});
