import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createServer } from 'vite';

let vite;
let render;
let LineageStep;
let OriginStep;
before(async () => {
  vite = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false,
    plugins: [svelte()],
    server: {middlewareMode: true, ws: false, watch: null},
  });
  [
    {render},
    {default: LineageStep},
    {default: OriginStep},
  ] = await Promise.all([
    vite.ssrLoadModule('svelte/server'),
    vite.ssrLoadModule('/src/builder/steps/LineageStep.svelte'),
    vite.ssrLoadModule('/src/builder/steps/OriginStep.svelte'),
  ]);
});
after(() => vite?.close());

function lineageFixture(book, parent, key, name, packVersion = '1.3.0', packId = `official.${book}`) {
  const identity = {packId, packVersion, revision: 1};
  const species = {...identity, entryId: `species.${book}.${parent}`};
  const entry = {...identity, entryId: `lineage.${book}.${key}`};
  const choice = {
    id: 'lineage', label: 'lineage', source: species, step: 'species', lineage: true, level: 1, min: 1, max: 1,
    options: [{id: 'entry-1', name, entry, available: true, issues: [], benefits: [], pendingChoices: []}],
  };
  return {
    campaignId: 'fixture', options: [], input: {species, classes: [], choices: {lineage: ['entry-1']}},
    evaluation: {choices: [choice], retainedChoices: {lineage: ['entry-1']}, issues: [], grants: []},
    onChange() {},
  };
}

test('draconic ancestry cards use the table name and keep the saved option selected', () => {
  const props = lineageFixture('phb-2024', 'dragonborn', 'dragonborn-xphb-dragonborn-gold', 'Dragonborn (Gold)', '1.2.0');
  const body = render(LineageStep, {props}).body;
  assert.match(body, /<input type="radio"[^>]* checked\b/u);
  assert.match(body, /aria-label="Dettagli di Gold"/u);
  assert.doesNotMatch(body, /Dragonborn \(Gold\)/u);
});

test('the supplement keeps the species variant name and shows only the ancestry on the lineage card', () => {
  const props = lineageFixture('fizban', 'dragonborn-metallic', 'dragonborn-metallic-ftd-dragonborn-metallic-brass', 'Dragonborn (Metallic; Brass)');
  const lineage = render(LineageStep, {props}).body;
  assert.match(lineage, /aria-label="Dettagli di Brass"/u);
  assert.doesNotMatch(lineage, /Dragonborn \(Metallic; Brass\)/u);

  const species = render(OriginStep, {props: {
    ...props, step: 'species', options: [{kind: 'species', name: 'Dragonborn (Metallic)', reference: props.input.species}],
  }}).body;
  assert.match(species, /aria-label="Dettagli di Dragonborn \(Metallic\)"/u);
});

test('a compound imported lineage uses the source name with its full proper noun', () => {
  const props = lineageFixture('phb-2024', 'elf', 'elf-xphb-elf-high-elf-lineage', 'Elf; High Elf Lineage');
  assert.match(render(LineageStep, {props}).body, /aria-label="Dettagli di High Elf"/u);
});

test('an explicit option label works on future imports and preserves a localized catalog title', () => {
  for (const [name, expected] of [['Dragonborn (Gold)', 'Gold ancestry'], ['Dragonide (Oro)', 'Dragonide (Oro)']]) {
    const props = lineageFixture('phb-2024', 'dragonborn', 'dragonborn-xphb-dragonborn-gold', name, '2.0.0');
    props.evaluation.choices[0].options[0].label = 'Gold ancestry';
    assert.ok(render(LineageStep, {props}).body.includes(`aria-label="Dettagli di ${expected}"`), name);
  }
});

test('a newly imported book uses its declared lineage option label', () => {
  const props = lineageFixture('atlas', 'paperfolk', 'paperfolk-at-paperfolk-brass', 'Paperfolk (Brass)', '1.0.0');
  props.evaluation.choices[0].options[0].label = 'Brass';
  assert.match(render(LineageStep, {props}).body, /aria-label="Dettagli di Brass"/u);
});

test('a species-qualified title outside the generated identity keeps its full name', () => {
  const props = lineageFixture('phb-2024', 'dragonborn', 'dragonborn-xphb-gold', 'Dragonborn (Gold)');
  assert.match(render(LineageStep, {props}).body, /aria-label="Dettagli di Dragonborn \(Gold\)"/u);
});

test('homebrew, an existing translation, and unrecognized releases keep their authored labels', () => {
  for (const [name, version, packId] of [
    ['Dragonborn (Gold)', '1.3.0', 'homebrew.fixture'],
    ['Dragonide (Oro)', '1.3.0', 'official.phb-2024'],
    ['Dragonborn (Gold)', '2.0.0', 'official.phb-2024'],
  ]) {
    const props = lineageFixture('phb-2024', 'dragonborn', 'dragonborn-xphb-dragonborn-gold', name, version, packId);
    assert.ok(render(LineageStep, {props}).body.includes(`aria-label="Dettagli di ${name}"`), name);
  }
});
