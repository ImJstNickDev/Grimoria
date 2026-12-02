import assert from 'node:assert/strict';
import test from 'node:test';
import { classAllocations, declaredProgression, isMulticlass, withLineage, withOrigin } from '../src/builder/origin-progression.ts';

const keeper = {entryId: 'class.lantern.keeper', packId: 'lantern', packVersion: '1.0.0', revision: 1};
const mapper = {...keeper, entryId: 'class.lantern.mapper'};
const revised = {...keeper, packVersion: '2.0.0', revision: 2};

test('single class allocation fills the whole target level with the selected revision', () => {
  assert.deepEqual(classAllocations([keeper, mapper], 3, false, revised), [revised, revised, revised]);
  assert.deepEqual(classAllocations([keeper], 3, false, undefined), [keeper, keeper, keeper]);
  assert.deepEqual(classAllocations([], 3, false, undefined), []);
});

test('multiclass allocation preserves the ordered history and leaves new rows unassigned', () => {
  const history = [keeper, mapper, keeper];
  assert.equal(isMulticlass(history), true);
  assert.equal(isMulticlass([keeper, revised]), true);
  assert.equal(isMulticlass([keeper, {...keeper}]), false);
  assert.deepEqual(classAllocations(history, 4, true, undefined), history);
  assert.deepEqual(classAllocations(history, 2, true, undefined), [keeper, mapper]);
});

test('supplement progression previews earlier subclass records at the parent unlock level', () => {
  const reaction = {target: 'feature.ledger.quick-action'};
  const insight = {target: 'feature.ledger.insight'};
  const detail = {
    kind: 'subclass',
    data: {levels: [{level: 4, features: [insight]}, {level: 1, features: [reaction]}, {level: 5}]},
    links: [
      {...reaction, name: 'Quick Action', releaseId: 'ledger-release', revision: 2},
      {...insight, name: 'Insight', releaseId: 'ledger-release', revision: 1},
    ],
  };
  const rows = declaredProgression(detail, 3);
  assert.deepEqual(rows.map(row => [row.level, row.entries.map(entry => entry.name)]), [[3, ['Quick Action']], [4, ['Insight']]]);
  assert.equal(rows[0].entries[0].releaseId, 'ledger-release');
  assert.equal(rows[0].entries[0].revision, 2);
});


test('changing species clears the old lineage without clearing independent draft choices', () => {
  const species = {...keeper, entryId: 'species.lantern.lanternfolk'};
  const next = {...keeper, entryId: 'species.lantern.reedfolk'};
  const stone = {...keeper, entryId: 'lineage.lantern.stone'};
  const build = {species, classes: [keeper], choices: {lineage: ['stone'], words: ['trade'], learned: ['lore']}};
  const choices = [{id: 'lineage', step: 'species', source: species}, {id: 'learned', step: 'features', source: keeper},
    {id: 'words', step: 'proficiencies', source: stone, parentChoiceId: 'lineage', parentOptionId: 'stone'}];
  assert.deepEqual(withOrigin(build, 'species', next, choices), {
    species: next, classes: [keeper], choices: {learned: ['lore']},
  });
  assert.deepEqual(withOrigin(build, 'species', {...species}, choices), build);
});


test('changing a background revision removes its bonus and kit choices while preserving base scores', () => {
  const background = {...keeper, entryId: 'background.lantern.chartmaker'};
  const next = {...background, packVersion: '1.1.0', revision: 2};
  const abilities = {method: 'standard-array', scores: {str: 8, dex: 13, con: 14, int: 12, wis: 15, cha: 10}};
  const build = {background, abilities, classes: [keeper], choices: {increase: ['wis'], kit: ['coins'], learned: ['lore']}};
  const choices = [{id: 'increase', step: 'abilities', source: background}, {id: 'kit', step: 'options', source: background},
    {id: 'learned', step: 'features', source: keeper}];
  assert.deepEqual(withOrigin(build, 'background', next, choices), {
    background: next, abilities, classes: [keeper], choices: {learned: ['lore']},
  });
});

test('changing lineage retains choices for the branches still selected', () => {
  const build = {classes: [keeper], choices: {lineage: ['stone', 'sand'], words: ['trade'], pronunciation: ['first'], moves: ['fast'], learned: ['lore']}};
  const groups = [{id: 'pronunciation', parentChoiceId: 'words', parentOptionId: 'trade'},
    {id: 'moves', parentChoiceId: 'lineage', parentOptionId: 'sand'},
    {id: 'words', parentChoiceId: 'lineage', parentOptionId: 'stone'}];
  assert.deepEqual(withLineage(build, 'lineage', ['reed', 'sand'], groups).choices, {
    lineage: ['reed', 'sand'], moves: ['fast'], learned: ['lore'],
  });
  assert.deepEqual(build.choices.words, ['trade']);
});
