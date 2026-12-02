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

test('the level slider covers levels 1 to 20 and shows the saved target immediately', async () => {
  const html = await markup('Level');
  const slider = html.match(/<input\b(?=[^>]*type="range")[^>]*>/g) ?? [];
  assert.equal(slider.length, 1);
  for (const [attribute, value] of Object.entries({min: 1, max: 20, step: 1, value: 12})) {
    assert.match(slider[0], new RegExp(`\\b${attribute}="${value}"`));
  }
  assert.match(slider[0], /aria-valuetext="Livello 12 di 20"/);
  assert.match(html, /class="level-d20[^>]*\bdata-level="12"/);
  assert.deepEqual([...html.matchAll(/data-d20-face="(\d+)"[^>]*>\s*<div[^>]*>\s*<span[^>]*>(\d+)<\/span>/g)].map(([, face, number]) => [Number(face), Number(number)]),
    Array.from({length: 20}, (_, index) => [index + 1, index + 1]));
});

test('each d20 level orients its own triangular facet upright, with opposites adding up to 21', async () => {
  const {d20Faces} = await vite.ssrLoadModule('/src/builder/steps/d20.ts');
  const matrix = value => value.slice('matrix3d('.length, -1).split(',').map(Number);
  const multiply = (left, right, row, column) => [0, 1, 2, 3].reduce((total, index) =>
    total + left[index * 4 + row] * right[column * 4 + index], 0);

  assert.equal(new Set(d20Faces.map(face => face.orientation)).size, 20);
  for (let index = 0; index < 20; index += 1) {
    const face = d20Faces[index];
    assert.equal(face.value, index + 1);
    const orientation = matrix(face.orientation);
    const transform = matrix(face.transform);
    for (let column = 0; column < 4; column += 1) {
      for (let row = 0; row < 4; row += 1) {
        assert.ok(Math.abs(multiply(orientation, transform, row, column) - Number(column === row)) < 1e-5);
      }
    }
    assert.ok(Math.abs(multiply(orientation, matrix(d20Faces[19 - index].transform), 2, 2) + 1) < 1e-5);
  }
});

test('class shows allocation controls without a second target level selector', async () => {
  const singleClass = await markup('Class');
  assert.doesNotMatch(singleClass, /<label\b[^>]*>Livello del personaggio<\/label>/);
  assert.match(singleClass, /Assegna i livelli rimanenti a Viandante/);
  const multiclass = await markup('Class', {multiclass: true});
  assert.match(multiclass, /Modifica la classe per livello/);
  assert.match(multiclass, /1 \/ 12 livelli assegnati/);
});
