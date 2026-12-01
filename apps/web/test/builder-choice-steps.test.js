import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createServer } from 'vite';

let vite;
let steps;
let render;
before(async () => {
  vite = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false,
    plugins: [svelte()],
    server: {middlewareMode: true, ws: false, watch: null},
  });
  const load = name => vite.ssrLoadModule(`/src/builder/steps/${name}Step.svelte`).then(module => module.default);
  steps = await Promise.all(['Options', 'Equipment', 'Proficiencies'].map(load));
  ({render} = await vite.ssrLoadModule('svelte/server'));
});
after(() => vite?.close());

const reference = entryId => ({packId: 'atlas', packVersion: '1.0.0', entryId, revision: 1});
const classRef = reference('class.atlas.traveller');
const background = reference('background.atlas.conservator');
const trait = reference('trait.atlas.fey-step');
const rope = reference('equipment.atlas.rope');
const currency = reference('currency.atlas.gold');
const navigation = reference('skill.atlas.navigation');
const history = reference('skill.atlas.history');
const cartography = reference('proficiency.atlas.cartography');
const options = [[classRef, 'Viandante'], [background, 'Conservatore'], [trait, 'Fey Step'],
  [navigation, 'Navigazione'], [history, 'Storia'], [cartography, 'Cartografia']]
  .map(([reference, name]) => ({reference, name, kind: reference.entryId.split('.')[0],
    proficiencyCategory: reference === cartography ? 'tool' : undefined}));
const option = (id, name, benefits = [], pendingChoices = []) => ({id, name, available: true, issues: [], benefits, pendingChoices});
const benefits = (entry, name, quantity) => [{kind: 'entry', entry, name, quantity}];
const group = (id, source, step, label, options, extra = {}) => ({id, source, step, label, options, level: 1, min: 1, max: 1, ...extra});

function markup(step, choices, selections, extra = {}, build = {}) {
  return render(steps[step], {props: {
    campaignId: 'fixture', options, input: {classes: [classRef], background, choices: selections, ...build},
    evaluation: {choices, retainedChoices: selections, issues: [], ...extra}, disabled: false, onChange() {},
  }}).body.replace(/<!--.*?-->/g, '');
}

test('both stages show every kit branch and only the active nested choice', () => {
  const classKits = group('class-kit', classRef, 'options', 'Kit di classe', [
    option('a', 'Ramo A', benefits(rope, 'Corda', 2), [{label: 'Scegli una mappa', min: 1, max: 1}]),
    option('b', 'Ramo B', benefits(currency, 'Monete d’oro', 35)),
    option('c', 'Ramo C', benefits(currency, 'Monete d’oro', 40)),
  ], {equipment: true});
  const backgroundKits = group('background-kit', background, 'options', 'Kit di background', [
    option('a', 'Mappa stellare'), option('b', 'Fondi personali', benefits(currency, 'Monete d’oro', 20)),
  ], {equipment: true});
  const child = group('class-map', classRef, 'options', 'Scegli una mappa', [option('island', 'Mappa dell’isola')],
    {equipment: true, parentChoiceId: classKits.id, parentOptionId: 'a'});
  const selections = {'class-kit': ['a'], 'background-kit': ['b']};
  for (const step of [0, 1]) {
    const html = markup(step, [classKits, backgroundKits, child], selections);
    assert.match(html, /Ramo C/);
    assert.match(html, /2 × Corda/);
    assert.match(html, /40 × Monete d’oro/);
    assert.match(html, /Mappa dell’isola/);
    assert.match(html, /Kit di background/);
    assert.equal(html.match(/Scegli una mappa/g)?.length, 1);
    const changed = markup(step, [classKits, backgroundKits, child], {...selections, 'class-kit': ['c']});
    assert.match(changed, /Scegli una mappa[\s\S]*1 da scegliere/);
    assert.doesNotMatch(changed, /Mappa dell’isola/);
  }
});

test('season effects and optional specialties appear together in Options', () => {
  const season = group('season', trait, 'options', 'Stagione iniziale', [
    option('spring', 'Primavera', [{kind: 'rule', description: 'Teletrasporta un alleato.'}]),
    option('summer', 'Estate', [{kind: 'rule', description: 'Infligge danni da fuoco.'}]),
    option('autumn', 'Autunno', [{kind: 'rule', description: 'Affascina una creatura.'}]),
    option('winter', 'Inverno', [{kind: 'rule', description: 'Spaventa una creatura.'}]),
  ]);
  const specialty = group('specialty', background, 'options', 'Specialità', [option('restorer', 'Restauro')], {min: 0});
  const html = markup(0, [season, specialty], {season: ['winter']});
  assert.match(html, /Fey Step/);
  for (const text of ['Primavera', 'Estate', 'Autunno', 'Inverno', 'Spaventa una creatura.', 'Restauro', 'Scelta facoltativa']) {
    assert.ok(html.includes(text), text);
  }
  assert.doesNotMatch(markup(1, [season, specialty], {}), /Restauro|Stagione iniziale/);
});

test('proficiencies display accepted selections and granted contributions under their own sources', () => {
  const proficiency = {...option('navigation', 'Navigazione'), entry: navigation};
  const choice = group('class-skill', classRef, 'proficiencies', 'Abilità di classe', [proficiency]);
  const html = markup(2, [choice], {'class-skill': ['navigation']}, {stats: {proficiencies: [
    {entry: navigation, key: navigation.entryId, sources: [classRef]},
    {entry: history, key: history.entryId, sources: [classRef, background]},
    {entry: cartography, key: cartography.entryId, sources: [background]},
  ]}});
  const groups = html.match(/<section class="builder-card proficiency-source[\s\S]*?<\/section>/g);
  assert.equal(groups?.length, 2);
  assert.match(groups[0], /Viandante[\s\S]*Concesse[\s\S]*Storia[\s\S]*Selezionate[\s\S]*Navigazione/);
  assert.match(groups[1], /Conservatore[\s\S]*Concesse[\s\S]*Storia[\s\S]*Cartografia/);
  assert.match(groups[1], /Cartografia[\s\S]*Strumento/);
  assert.doesNotMatch(groups[1], /Selezionate|type="radio"/);
});


test('equipment keeps armor from later progression available outside the starting budget', () => {
  const armor = reference('armor.atlas.guardian');
  const html = markup(1, [], {}, {
    grants: [{source: classRef, level: 3, benefit: {kind: 'entry', entry: armor, quantity: 1}}],
    shop: {sources: [], purchases: [], coins: {}, budgetCopper: 0, spentCopper: 0, remainingCopper: 0},
  }, {equipped: [armor]});
  assert.match(html, /aria-label="Equipaggia Voce del Compendium"/);
  assert.doesNotMatch(html, /da rimuovere/);
});
