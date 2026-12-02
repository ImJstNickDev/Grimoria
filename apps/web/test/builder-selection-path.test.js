import assert from 'node:assert/strict';
import test from 'node:test';
import {
  resolveWizardStep, visitedWizardSteps, wizardIssues, wizardNavigation, wizardOnRefresh,
} from '../src/builder/draft-session.ts';

const species = {entryId: 'species.lantern', packId: 'example', packVersion: '1.0.0', revision: 1};
const classRef = {...species, entryId: 'class.scribe'};
const group = {id: 'scribe/levels/3/subclass', step: 'class', subclass: true, min: 1, options: []};
const lineage = {id: 'lantern/inheritance', step: 'species', lineage: true, min: 1, options: []};
const evaluation = {choices: [group], issues: [{path: group.id}], retainedChoices: {}};
const draft = {id: 'draft', mode: 'guided', targetLevel: 3,
  build: {species, classes: [classRef, classRef, classRef], choices: {}}};

test('only applicable choices contribute numbered steps after their parent', () => {
  const both = {...evaluation, choices: [lineage, group]};
  assert.deepEqual(visitedWizardSteps(both).slice(0, 6).map(({id}) => id), ['species', 'lineage', 'level', 'class', 'subclass', 'background']);
  assert.equal(visitedWizardSteps(both).length, 14);
  assert.deepEqual(visitedWizardSteps(evaluation).slice(0, 5).map(({id}) => id), ['species', 'level', 'class', 'subclass', 'background']);
  assert.equal(visitedWizardSteps(evaluation).length, 13);
  assert.deepEqual(visitedWizardSteps(null).slice(0, 4).map(({id}) => id), ['species', 'level', 'class', 'background']);
  assert.equal(visitedWizardSteps(null).length, 12);
  assert.equal(wizardNavigation('class', draft.build, both, draft.build).phase, 4);
  assert.equal(wizardNavigation('subclass', draft.build, both, draft.build).phase, 5);
  assert.equal(wizardNavigation('profile', draft.build, both, draft.build).phase, 14);
  assert.equal(wizardNavigation('profile', draft.build, null, null).phase, 12);
});

test('a required subclass with no access is routed to subclass instead of class', () => {
  assert.deepEqual(wizardIssues(evaluation).get('subclass'), evaluation.issues);
  assert.equal(resolveWizardStep({...draft, evaluation}), 'subclass');
});

test('a lineage with no visible options keeps its own review step before class allocation', () => {
  const report = {choices: [lineage, group], issues: [{path: `/${lineage.id}/unavailable`}], retainedChoices: {}};
  assert.deepEqual(wizardIssues(report).get('lineage'), report.issues);
  assert.equal(resolveWizardStep({...draft, evaluation: report, targetLevel: 4}), 'lineage');
});

test('a regular choice declared at class stays in class and never opens subclass', () => {
  const declared = {...group, subclass: undefined};
  const report = {...evaluation, choices: [declared]};
  assert.equal(visitedWizardSteps(report).length, 12);
  assert.deepEqual(wizardIssues(report).get('class'), report.issues);
});

test('legacy saved positions and the previous persisted subclass position are retained', () => {
  assert.equal(resolveWizardStep({...draft, evaluation, wizardStep: 'class'}), 'class');
  assert.equal(resolveWizardStep({...draft, evaluation, wizardStep: 'background'}), 'background');
  assert.equal(resolveWizardStep({...draft, evaluation, wizardStep: 'level'}), 'level');
  assert.equal(resolveWizardStep({...draft, evaluation, wizardStep: 'lineage'}), 'lineage');
  assert.equal(wizardOnRefresh(null, {...draft, evaluation, wizardStep: 'subclass'}).step, 'subclass');
  const noUnlock = {...draft, evaluation: {choices: [], issues: []}, wizardStep: 'subclass'};
  assert.equal(wizardOnRefresh(null, noUnlock).savedStep, 'subclass');
  assert.equal(wizardOnRefresh(null, noUnlock).step, 'subclass');
});

test('an incomplete allocation resumes class before a subclass already unlocked', () => {
  assert.equal(resolveWizardStep({...draft, evaluation, targetLevel: 4}), 'class');
});

test('a species change waits for its own evaluation before advancing past a possible lineage', () => {
  const updated = {...draft.build, species: {...species, entryId: 'species.salt'}};
  const stale = wizardNavigation('species', updated, evaluation, draft.build);
  assert.equal(stale.waiting, true);
  const report = {...evaluation, choices: [lineage, group]};
  const confirmed = wizardNavigation('species', updated, report, updated);
  assert.equal(confirmed.waiting, false);
  assert.equal(confirmed.next.id, 'lineage');
});

test('subclass navigation reuses a confirmed allocation while an unrelated edit is pending', () => {
  const updated = {...draft.build, choices: {language: ['signs']}};
  const sameAllocation = wizardNavigation('class', updated, evaluation, draft.build, true);
  assert.equal(sameAllocation.waiting, false);
  assert.equal(sameAllocation.next.id, 'subclass');
  const lowerLevel = {...updated, classes: [classRef]};
  assert.equal(wizardNavigation('class', lowerLevel, evaluation, draft.build).waiting, true);
});

test('going back from Level keeps a confirmed lineage through edits from another origin', () => {
  const report = {...evaluation, choices: [lineage, group]};
  const edited = {...draft.build, choices: {'wordbook@example@1.0.0@1/character-languages/initial': ['signals']}};
  const path = wizardNavigation('level', edited, report, draft.build, true);
  assert.equal(path.previous.id, 'lineage');
  assert.equal(path.phase, 3);
});

test('a species choice that could open nested lineages has to finish evaluating before advancing', () => {
  const groupId = 'species.lantern@example@1.0.0@1/species/inheritance';
  const updated = {...draft.build, choices: {[groupId]: ['torch']}};
  assert.equal(wizardNavigation('species', updated, evaluation, draft.build).waiting, true);
});

test('a pending prerequisite change cannot skip a subclass that was previously unavailable', () => {
  const noUnlock = {...evaluation, choices: []};
  const updated = {...draft.build, abilities: {method: 'standard-array', scores: {wis: 14}}};
  assert.equal(wizardNavigation('class', updated, noUnlock, draft.build, true).waiting, true);
});

test('a pending earlier class choice can invalidate an unlocked subclass', () => {
  const choiceId = 'class.scribe@example@1.0.0@1/levels/class.scribe@example@1.0.0@1/1/specialty';
  const updated = {...draft.build, choices: {[choiceId]: ['fieldwork']}};
  const pending = wizardNavigation('subclass', updated, evaluation, draft.build, true);
  assert.equal(pending.waiting, true);
  assert.equal(pending.fallback, undefined);
  assert.equal(pending.conditional.subclass, null);
});

test('a purchase preview preserves a confirmed absence of subclass', () => {
  const noUnlock = {...evaluation, choices: []};
  const supply = {...species, entryId: 'item.ink'};
  const updated = {...draft.build, purchases: [{entry: supply, quantity: 2}]};
  const pending = wizardNavigation('class', updated, noUnlock, draft.build, true);
  assert.equal(pending.waiting, false);
  assert.equal(pending.next.id, 'background');
});

test('an optional saved step remains visible while loading and returns to its parent once unavailable', () => {
  const loading = wizardNavigation('lineage', draft.build, null, null);
  assert.equal(loading.fallback, undefined);
  assert.equal(loading.previous.id, 'species');
  assert.equal(loading.waiting, true);
  const confirmed = wizardNavigation('lineage', draft.build, evaluation, draft.build);
  assert.equal(confirmed.fallback, 'species');
  const noUnlock = {...evaluation, choices: []};
  assert.equal(wizardNavigation('subclass', draft.build, noUnlock, draft.build).fallback, 'class');
});
