import assert from 'node:assert/strict';
import test from 'node:test';
import { abilityBreakdown, canAdjustPointBuy, hitPointRows, pointBuySpent, verifiedHitPoints } from '../src/builder/stats-steps.ts';

import { abilityChoiceLabel } from '../src/builder/labels.ts';
const reference = entryId => ({packId: 'test', packVersion: '1.0.0', entryId, revision: 1});
const background = reference('background.test.scribe');
const mage = reference('class.test.mage');
const fighter = reference('class.test.fighter');
const assignment = {method: 'point-buy', scores: {str: 8, dex: 15, con: 14, int: 15, wis: 10, cha: 8}};
const contribution = (amount, level, source = null, operation = 'add', applied = true) =>
  ({amount, level, source, operation, applied, description: ''});
const derived = (base, value, contributions = []) => ({base, value, contributions});
const stats = values => ({values, resources: [], proficiencies: [], diagnostics: []});

const evaluation = {
  abilities: assignment, choices: [], retainedChoices: {}, issues: [], classLevels: [], levels: [], grants: [], complete: false,
};

const build = {classes: [mage, fighter, mage], choices: {}, hpRolls: {2: 3}};
const hpEvaluation = {
  ...evaluation,
  levels: [
    {level: 1, class: mage, classLevel: 1, hitDie: 6},
    {level: 2, class: fighter, classLevel: 1, hitDie: 10},
    {level: 3, class: mage, classLevel: 2, hitDie: 6},
  ],
  stats: stats({
    'ability.con.modifier': derived(-4, -4),
    'hp.maximum': derived(13, 6, [
      contribution(6, 1, mage, 'set'), contribution(-4, 1),
      contribution(3, 2, fighter, 'set'), contribution(-4, 2), contribution(2, 2),
      contribution(4, 3, mage, 'set'), contribution(-4, 3), contribution(1, 3),
      contribution(2, 3, background),
    ]),
  }),
};

test('point buy charges the actual next increment and still allows repairing a legacy overspend', () => {
  assert.equal(pointBuySpent(assignment.scores), 27);
  assert.equal(canAdjustPointBuy(13, 1, 1), false);
  assert.equal(canAdjustPointBuy(13, 1, 2), true);
  assert.equal(canAdjustPointBuy(15, 1, 9), false);
  assert.equal(canAdjustPointBuy(15, -1, -2), true);
  assert.equal(canAdjustPointBuy(8, -1, 0), false);
});

test('ability breakdown shows only applied sourced bonuses and uses the server effective modifier', () => {
  const species = reference('species.test.elf');
  const evaluated = {
    ...evaluation,
    stats: stats({
      'ability.con': derived(14, 16, [
        contribution(14, null, null, 'set', false), contribution(1, 0, species, 'set', false),
        contribution(2, 0, background),
      ]),
      'ability.con.modifier': derived(3, 4),
    }),
  };
  assert.deepEqual(abilityBreakdown('con', assignment, evaluated), {
    base: 14, total: 16, modifier: 4, increases: [contribution(2, 0, background)],
  });
});

test('an assigned score previews its evaluated origin increase before the remaining scores are assigned', () => {
  const rolls = {method: 'physical-rolls', scores: {...assignment.scores, str: 0, con: 9}};
  const evaluated = {...evaluation, abilities: rolls, grants: [{
    source: background, level: 0, benefit: {kind: 'modifier', modifier: {stat: 'ability.con', operation: 'add', value: 2}},
  }]};
  const result = abilityBreakdown('con', rolls, evaluated);
  assert.equal(result.total, 11);
  assert.equal(result.modifier, 0);
  assert.deepEqual(result.increases.map(({source, amount}) => [source, amount]), [[background, 2]]);
  assert.equal(abilityBreakdown('str', rolls, evaluated).total, null);
});

test('only the first character level maximizes the die, while subsequent levels add a minimum of one HP', () => {
  const rows = hitPointRows(build, hpEvaluation);
  assert.deepEqual(rows.map(({level, sides, method, base, constitution, total}) =>
    [level, sides, method, base, constitution, total]), [
    [1, 6, 'maximum', 6, -4, 2],
    [2, 10, 'physical', 3, -4, 1],
    [3, 6, 'fixed', 4, -4, 1],
  ]);
  const summary = verifiedHitPoints(rows, hpEvaluation);
  assert.equal(summary?.value, 6);
  assert.deepEqual(summary?.adjustments, [contribution(2, 3, background)]);
});

test('a class or roll change does not display a total from an older evaluation', () => {
  const changedClass = {...build, classes: [mage, mage, mage]};
  assert.equal(hitPointRows(changedClass, hpEvaluation)[1].sides, null);
  assert.equal(verifiedHitPoints(hitPointRows(changedClass, hpEvaluation), hpEvaluation), null);

  const changedRoll = {...build, hpRolls: {2: 8}};
  assert.equal(hitPointRows(changedRoll, hpEvaluation)[1].base, 8);
  assert.equal(verifiedHitPoints(hitPointRows(changedRoll, hpEvaluation), hpEvaluation), null);
});

test('the chosen physical method remains visible with an invalid draft roll for correction', () => {
  const invalid = {...build, hpRolls: {2: 12}};
  const row = hitPointRows(invalid, hpEvaluation)[1];
  assert.equal(row.method, 'physical');
  assert.equal(row.total, null);
  assert.equal(verifiedHitPoints(hitPointRows(invalid, hpEvaluation), hpEvaluation), null);
});

test('legacy ability choices show the affected rows and values instead of internal IDs', () => {
  const option = {id: 'ability-wis-2-con-1', name: 'ability wis 2 con 1', benefits: [
    {kind: 'modifier', modifier: {stat: 'ability.wis', operation: 'add', value: 2}},
    {kind: 'modifier', modifier: {stat: 'ability.con', operation: 'add', value: 1}},
  ]};
  assert.equal(abilityChoiceLabel(option), 'Saggezza +2, Costituzione +1');
  assert.equal(abilityChoiceLabel({...option, name: 'Intuito temprato'}), 'Intuito temprato');
  assert.equal(abilityChoiceLabel({name: 'ability package', id: 'ability-package', benefits: [], pendingChoices: [{label: 'Aumenti'}]}), 'Distribuisci gli aumenti');
});
