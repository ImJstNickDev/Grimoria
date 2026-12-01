import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createServer } from 'vite';

let vite;
let render;
let steps;
before(async () => {
  vite = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false,
    plugins: [svelte()],
    server: {middlewareMode: true, ws: false, watch: null},
  });
  steps = Object.fromEntries(await Promise.all(['Class', 'Subclass', 'Origin'].map(async name => {
    const {default: step} = await vite.ssrLoadModule(`/src/builder/steps/${name}Step.svelte`);
    return [name, step];
  })));
  ({render} = await vite.ssrLoadModule('svelte/server'));
});
after(() => vite?.close());

const reference = entryId => ({packId: 'atlas', packVersion: '1.0.0', entryId, revision: 1});
const classRef = reference('class.atlas.traveller');
const subclass = reference('subclass.atlas.wanderer');
const species = reference('species.atlas.sylvan');
const background = reference('background.atlas.conservator');
const options = [[classRef, 'Viandante'], [subclass, 'Sentiero delle maree'], [species, 'Silvano'], [background, 'Conservatore']]
  .map(([reference, name]) => ({reference, name, kind: reference.entryId.split('.')[0], sourceName: 'Atlante', edition: '2024'}));
const subclassChoice = {id: 'subclass', label: 'Sottoclasse', source: classRef, step: 'class', subclass: true, level: 2,
  min: 1, max: 1, options: [{id: 'wanderer', name: 'Sentiero delle maree', entry: subclass, available: true, issues: [], benefits: []}]};
const lineageChoice = {id: 'lineage', label: 'Lignaggio', source: species, step: 'species', level: 1, min: 1, max: 1,
  options: [{id: 'coast', name: 'Costiero', available: true, issues: [], benefits: []}]};

function markup(step, extra = {}) {
  return render(steps[step], {props: {
    campaignId: 'fixture', options, input: {classes: [classRef, classRef], species, background, choices: {subclass: ['wanderer']}},
    evaluation: {choices: [subclassChoice, lineageChoice], retainedChoices: {}, issues: [], grants: [],
      levels: [{class: classRef, level: 2, classLevel: 2, hitDie: 8}], classLevels: [{class: classRef, level: 2}],
      subclassUnlocks: [{class: classRef, classLevels: [2, 4]}], speciesSizes: ['medium'],
      originAbilityPlan: {source: background, eligible: ['str', 'dex', 'wis']}},
    onChange() {}, onTargetLevel() {}, onMulticlass() {}, targetLevel: 2, disabled: false, ...extra,
  }}).body.replace(/<!--.*?-->/g, '');
}

test('class and subclass cards keep level data inside the details dialog', () => {
  const classMarkup = markup('Class');
  assert.match(classMarkup, /Livello del personaggio<\/label>/u);
  assert.match(classMarkup, /aria-label="Dettagli di Viandante"/u);
  assert.doesNotMatch(classMarkup, /data-choice-inspector|Livello di classe 2|Personaggio di livello 2|Sottoclasse disponibile al livello/u);

  const subclassMarkup = markup('Subclass');
  assert.match(subclassMarkup, /aria-label="Dettagli di Sentiero delle maree"/u);
  assert.doesNotMatch(subclassMarkup, /data-choice-inspector|Livello di classe 2|Personaggio di livello 2/u);
});

test('species and background passive facts stay off the card grid', () => {
  const speciesMarkup = markup('Origin', {step: 'species'});
  assert.match(speciesMarkup, /aria-label="Dettagli di Silvano"/u);
  assert.match(speciesMarkup, /<legend\b[^>]*>Lignaggio<\/legend>[\s\S]*type="radio"[\s\S]*>Costiero<\/span>/u);
  assert.doesNotMatch(speciesMarkup, /data-choice-inspector|Taglia · Media/u);

  const backgroundMarkup = markup('Origin', {step: 'background'});
  assert.match(backgroundMarkup, /aria-label="Dettagli di Conservatore"/u);
  assert.doesNotMatch(backgroundMarkup, /data-choice-inspector|Benefici del background/u);
});
