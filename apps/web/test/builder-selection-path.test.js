import assert from 'node:assert/strict';
import test from 'node:test';
import {
  resolveWizardStep, visitedWizardSteps, wizardIssues, wizardOnRefresh, wizardPhase,
} from '../src/builder/draft-session.ts';

const species = {entryId: 'species.lantern', packId: 'example', packVersion: '1.0.0', revision: 1};
const classRef = {...species, entryId: 'class.scribe'};
const group = {id: 'scribe/levels/3/subclass', step: 'class', subclass: true, min: 1, options: []};
const evaluation = {choices: [group], issues: [{path: group.id}], retainedChoices: {}};
const draft = {id: 'draft', mode: 'guided', targetLevel: 3,
  build: {species, classes: [classRef, classRef, classRef], choices: {}}};

test('subclass is a separate visited screen within the eleven logical phases', () => {
  assert.deepEqual(visitedWizardSteps(evaluation).slice(0, 4).map(({id}) => id), ['species', 'class', 'subclass', 'background']);
  assert.equal(visitedWizardSteps(evaluation).length, 12);
  assert.deepEqual(visitedWizardSteps(null).slice(0, 3).map(({id}) => id), ['species', 'class', 'background']);
  assert.equal(visitedWizardSteps(null).length, 11);
  assert.equal(wizardPhase('class'), wizardPhase('subclass'));
  assert.equal(wizardPhase('profile'), 11);
});

test('a required subclass with no access is routed to subclass instead of class', () => {
  assert.deepEqual(wizardIssues(evaluation).get('subclass'), evaluation.issues);
  assert.equal(resolveWizardStep({...draft, evaluation}), 'subclass');
});

test('a regular choice declared at class stays in class and never opens subclass', () => {
  const declared = {...group, subclass: undefined};
  const report = {...evaluation, choices: [declared]};
  assert.equal(visitedWizardSteps(report).length, 11);
  assert.deepEqual(wizardIssues(report).get('class'), report.issues);
});

test('legacy saved positions and the previous persisted subclass position are retained', () => {
  assert.equal(resolveWizardStep({...draft, evaluation, wizardStep: 'class'}), 'class');
  assert.equal(resolveWizardStep({...draft, evaluation, wizardStep: 'background'}), 'background');
  assert.equal(wizardOnRefresh(null, {...draft, evaluation, wizardStep: 'subclass'}).step, 'subclass');
  const noUnlock = {...draft, evaluation: {choices: [], issues: []}, wizardStep: 'subclass'};
  assert.equal(wizardOnRefresh(null, noUnlock).savedStep, 'subclass');
  assert.equal(wizardOnRefresh(null, noUnlock).step, 'subclass');
});

test('an incomplete allocation resumes class before a subclass already unlocked', () => {
  assert.equal(resolveWizardStep({...draft, evaluation, targetLevel: 4}), 'class');
});
