import assert from 'node:assert/strict';
import test from 'node:test';
import {
  draftOnRefresh, hasUnsavedWizardStep, pruneTranscription, resolveWizardStep,
  trimBuildLevels, unretainedChoices, wizardIssues, wizardNavigation, wizardOnRefresh, wizardProgress,
  visitWizardStep, wizardOnBuildChange,
} from '../src/builder/draft-session.ts';
import { wizardIssueLabels } from '../src/builder/labels.ts';

const current = {draftId: 'draft-1', revision: 3, name: 'Fiamma', dirty: true};

function remote(revision) {
  return {id: 'draft-1', revision, name: 'Onda', build: {classes: [], choices: {}}, targetLevel: 1};
}

test('a newer revision after reconnect protects local edits from accidental overwrite', () => {
  const {buffer, conflicted} = draftOnRefresh(current, remote(4));
  assert.equal(buffer, current);
  assert.equal(conflicted, true);
});

test('same revision after reconnect preserves in-progress edits and supports saving', () => {
  const {buffer, conflicted} = draftOnRefresh(current, remote(3));
  assert.equal(buffer, current);
  assert.equal(conflicted, false);
});

test('a clean draft takes the latest authorized revision', () => {
  const {buffer, conflicted} = draftOnRefresh({...current, dirty: false}, remote(4));
  assert.equal(buffer.revision, 4);
  assert.equal(buffer.name, 'Onda');
  assert.equal(buffer.dirty, false);
  assert.equal(conflicted, false);
});

test('a fresh draft can open with the database default empty build', () => {
  const {buffer} = draftOnRefresh(null, {...remote(1), build: {}});
  assert.deepEqual(buffer.build, {classes: [], choices: {}});
});

const species = {packId: 'pubblico', packVersion: '1.0.0', entryId: 'species.elfo', revision: 1};
const background = {...species, entryId: 'background.accolito'};
const initialClass = {...species, entryId: 'class.guerriero'};
const build = {species, background, classes: [initialClass], abilities: {method: 'standard-array'}, choices: {}};

test('a saved wizard step takes precedence over incomplete selections', () => {
  assert.equal(resolveWizardStep({...remote(4), wizardStep: 'equipment'}), 'equipment');
});

test('only navigation away from the persisted or inferred starting step is unsaved', () => {
  const legacy = {...remote(4), mode: 'guided', build: {...build, background: null}};
  const first = wizardOnRefresh(null, legacy);
  assert.equal(first.step, 'background');
  assert.equal(hasUnsavedWizardStep(first), false);
  assert.equal(hasUnsavedWizardStep({...first, step: 'abilities'}), true);
});

test('refresh preserves an unsaved step until it is saved or the draft changes', () => {
  const previous = {...remote(3), mode: 'guided', wizardStep: 'class'};
  const position = visitWizardStep(wizardOnRefresh(null, previous), 'equipment');
  const draft = {...remote(4), mode: 'guided', wizardStep: 'abilities'};
  assert.equal(wizardOnRefresh(position, draft).step, 'equipment');
  assert.equal(wizardOnRefresh(position, draft).savedStep, 'abilities');
  const saved = wizardOnRefresh(position, {...draft, wizardStep: 'equipment', wizardReached: position.reached});
  assert.equal(hasUnsavedWizardStep(saved), false);
  assert.equal(wizardOnRefresh(position, {...draft, id: 'draft-2'}).step, 'abilities');
  assert.equal(wizardOnRefresh(position, {...draft, mode: 'transcription'}), null);
});

const evaluated = {choices: [], issues: [], retainedChoices: {}};

function progress(position, working = build, evaluation = evaluated, pending = false) {
  const navigation = wizardNavigation(position.step, working, evaluation, working);
  return wizardProgress(navigation, position.reached, working, 1, evaluation, pending);
}

test('a fresh draft offers no jump to future steps', () => {
  const draft = {...remote(1), mode: 'guided', build: {classes: [], choices: {}}};
  const position = wizardOnRefresh(null, draft);
  const {steps, completed} = progress(position, draft.build);
  assert.equal(completed, 0);
  assert.equal(steps.find(step => step.id === 'species').status, 'current');
  assert.equal(steps.find(step => step.id === 'level').status, 'future');
  assert.equal(steps.some(step => step.canJump), false);
});

test('returning to the saved screen after visiting a subsequent step still requires a save', () => {
  const original = wizardOnRefresh(null, {...remote(1), mode: 'guided', wizardStep: 'species'});
  const position = visitWizardStep(visitWizardStep(original, 'level'), 'species');
  assert.equal(hasUnsavedWizardStep(position), true);
  const restored = wizardOnRefresh(null, {...remote(2), mode: 'guided', wizardStep: 'species', wizardReached: position.reached});
  assert.equal(restored.step, 'species');
  assert.equal(hasUnsavedWizardStep(restored), false);
  assert.equal(progress(restored).steps.find(step => step.id === 'level').canJump, true);
});

test('a reached future destination cannot skip over an invalid earlier step', () => {
  const draft = {...remote(1), mode: 'guided', wizardStep: 'class', build, evaluation: evaluated,
    wizardReached: ['species', 'level', 'class', 'background', 'abilities']};
  const position = wizardOnRefresh(null, draft);
  const issue = {code: 'reference_unavailable', path: '/background'};
  const {steps} = progress(position, {...build, background: undefined}, {...evaluated, issues: [issue]});
  assert.equal(steps.find(step => step.id === 'background').status, 'review');
  assert.equal(steps.find(step => step.id === 'background').canJump, true);
  assert.equal(steps.find(step => step.id === 'abilities').canJump, false);
  assert.equal(steps.find(step => step.id === 'species').canJump, true);
});

test('a new conditional step stays unreached and prevents a jump past it', () => {
  const draft = {...remote(1), mode: 'guided', wizardStep: 'species', build,
    wizardReached: ['species', 'level', 'class'], evaluation: evaluated};
  const evaluation = {...evaluated, choices: [{id: 'inheritance', step: 'species', lineage: true, min: 0}]};
  const {steps} = progress(wizardOnRefresh(null, draft), build, evaluation);
  assert.equal(steps.find(step => step.id === 'lineage').status, 'future');
  assert.equal(steps.find(step => step.id === 'class').canJump, false);
});

test('pending evaluation stops forward shortcuts while preserving a way back', () => {
  const draft = {...remote(1), mode: 'guided', wizardStep: 'level', build, evaluation: evaluated,
    wizardReached: ['species', 'level', 'class']};
  const {steps, completed} = progress(wizardOnRefresh(null, draft), build, evaluated, true);
  assert.equal(completed, 0);
  assert.equal(steps.find(step => step.id === 'species').status, 'unverified');
  assert.equal(steps.find(step => step.id === 'class').canJump, false);
  assert.equal(steps.find(step => step.id === 'species').canJump, true);
});

test('a species change removes an obsolete lineage from progress until the new branch is confirmed', () => {
  const oldEvaluation = {...evaluated, choices: [{id: 'species/heritage', step: 'species', lineage: true, min: 1}]};
  const next = {...build, species: {...species, entryId: 'species.nano'}};
  const draft = {...remote(1), mode: 'guided', wizardStep: 'species', build, evaluation: oldEvaluation,
    wizardReached: ['species', 'lineage', 'level', 'class']};
  const position = wizardOnBuildChange(wizardOnRefresh(null, draft), build, next);
  const navigation = wizardNavigation(position.step, next, oldEvaluation, build);
  assert.equal(navigation.steps.some(step => step.id === 'lineage'), false);
  assert.equal(navigation.waiting, true);
  const {steps} = progress(position, next, oldEvaluation);
  assert.equal(steps.find(step => step.id === 'lineage').status, 'future');
  assert.equal(steps.find(step => step.id === 'class').canJump, false);
});

test('a backward shortcut cannot cross an unresolved conditional step absent from the previous path', () => {
  const draft = {...remote(1), mode: 'guided', wizardStep: 'class', build, evaluation: evaluated,
    wizardReached: ['species', 'level', 'class']};
  const position = wizardOnRefresh(null, draft);
  const next = {...build, species: {...species, entryId: 'species.nano'}};
  const navigation = wizardNavigation(position.step, next, evaluated, build);
  const {steps} = wizardProgress(navigation, position.reached, next, 1, evaluated, true);
  assert.equal(steps.find(step => step.id === 'species').canJump, true);
  assert.equal(steps.find(step => step.id === 'level').canJump, false);
});

test('a stale diagnostic cannot block backward shortcuts while the current build is evaluated', () => {
  const draft = {...remote(1), mode: 'guided', wizardStep: 'options', build, evaluation: evaluated,
    wizardReached: ['species', 'level', 'class', 'background', 'abilities', 'features', 'proficiencies', 'options']};
  const stale = {...evaluated, issues: [{code: 'reference_unavailable', path: '/background'}]};
  const {steps} = progress(wizardOnRefresh(null, draft), build, stale, true);
  assert.equal(steps.find(step => step.id === 'abilities').canJump, true);
  assert.equal(steps.find(step => step.id === 'background').status, 'unverified');
});

test('a known incomplete ancestor still prevents backward shortcuts beyond it during evaluation', () => {
  const draft = {...remote(1), mode: 'guided', wizardStep: 'abilities', build, evaluation: evaluated,
    wizardReached: ['species', 'level', 'class', 'background', 'abilities']};
  const {steps} = progress(wizardOnRefresh(null, draft), {...build, classes: []}, evaluated, true);
  assert.equal(steps.find(step => step.id === 'class').canJump, true);
  assert.equal(steps.find(step => step.id === 'class').status, 'review');
  assert.equal(steps.find(step => step.id === 'background').canJump, false);
});

test('changing classes forgets only the reached subclass branch', () => {
  const evaluation = {...evaluated, choices: [
    {id: 'species/lineage', step: 'species', lineage: true, min: 0},
    {id: 'class/subclass', step: 'class', subclass: true, min: 0},
  ]};
  const draft = {...remote(1), mode: 'guided', wizardStep: 'class', build, evaluation,
    wizardReached: ['species', 'lineage', 'level', 'class', 'subclass', 'background']};
  const after = {...build, classes: [{...initialClass, entryId: 'class.mago'}]};
  const position = wizardOnBuildChange(wizardOnRefresh(null, draft), build, after);
  assert.deepEqual(position.reached, ['species', 'lineage', 'level', 'class', 'background']);
  const {steps} = progress(position, after, evaluation);
  assert.equal(steps.find(step => step.id === 'subclass').status, 'future');
  assert.equal(steps.find(step => step.id === 'background').canJump, false);
});

test('a fresh or partial legacy wizard resumes at the first core selection still missing', () => {
  assert.equal(resolveWizardStep({...remote(1), build: {}}), 'species');
  assert.equal(resolveWizardStep({...remote(4), build: {...build, background: null}}), 'background');
  assert.equal(resolveWizardStep({...remote(4), build, targetLevel: 2}), 'class');
});

test('a legacy wizard with core selections resumes at the earliest unresolved choice', () => {
  const choice = {id: 'language', step: 'proficiencies', min: 1};
  const equipmentIssue = {code: 'unavailable', path: '/equipped/0', message: 'Oggetto indisponibile.'};
  const evaluation = {choices: [choice], retainedChoices: {}, issues: [equipmentIssue]};
  assert.equal(resolveWizardStep({...remote(4), build, evaluation}), 'proficiencies');
  assert.equal(resolveWizardStep({...remote(4), build, evaluation: {...evaluation, retainedChoices: {language: ['a']}}}), 'equipment');
  assert.equal(resolveWizardStep({...remote(4), build, evaluation: {choices: [], issues: []}}), 'profile');
  assert.equal(resolveWizardStep({...remote(4), build,
    evaluation: {choices: [], issues: [], originChoicesNeedReview: true}}), 'abilities');
});

test('choice and replacement problems lead to their own wizard step', () => {
  const languageIssue = {code: 'invalid_choice', path: '/species.ref/lineage/language/old', message: 'Lingua indisponibile.'};
  const replacementIssue = {code: 'invalid_replacement', path: 'class.ref/replacement-spell', message: 'Sostituzione non valida.'};
  const issues = wizardIssues({choices: [
    {id: 'species.ref/lineage', step: 'species'},
    {id: 'species.ref/lineage/language', step: 'proficiencies'},
  ],
    replacements: [{id: 'class.ref/replacement-spell', kind: 'spell'}], issues: [replacementIssue, languageIssue]});
  assert.deepEqual(issues.get('proficiencies'), [languageIssue]);
  assert.deepEqual(issues.get('spells'), [replacementIssue]);
});

test('origin grants use their own step for paths with or without a leading slash', () => {
  const speciesIssue = {code: 'grant_unavailable', path: 'species', count: 2, message: 'Beneficio non disponibile.'};
  const backgroundIssue = {code: 'reference_unavailable', path: '/background', message: 'Voce non disponibile.'};
  const evaluation = {choices: [], issues: [speciesIssue, backgroundIssue]};
  assert.deepEqual(wizardIssues(evaluation).get('species'), [speciesIssue]);
  assert.deepEqual(wizardIssues(evaluation).get('background'), [backgroundIssue]);
  assert.equal(resolveWizardStep({...remote(4), build, evaluation}), 'species');
});

test('the checklist preserves the total number of unavailable grants for the step', () => {
  const missing = {code: 'grant_unavailable', path: 'species', count: 2, message: 'Beneficio non disponibile.'};
  const other = {code: 'reference_unavailable', path: '/species', message: 'Voce non disponibile.'};
  const labels = wizardIssueLabels([missing, {...missing, path: 'species/lineage'}, other, other]);
  assert.equal(labels.length, 2);
  assert.match(labels.find(label => label !== other.message), /\b4\b/);
});

test('choices to revisit are named when the group remains and counted when it disappeared', () => {
  const selected = {...build, choices: {stillValid: ['a'], language: ['b', 'c'], oldGroup: ['d']}};
  const evaluation = {retainedChoices: {stillValid: ['a'], language: ['b']}, choices: [{id: 'language', label: 'Lingue'}]};
  assert.deepEqual(unretainedChoices(selected, evaluation), [{id: 'language', label: 'Lingue'}, {id: 'oldGroup'}]);
});

test('lowering the target level keeps physical rolls from the surviving levels', () => {
  const rolled = {...build, classes: [initialClass, initialClass, initialClass], hpRolls: {2: 3, 3: 7}};
  assert.deepEqual(trimBuildLevels(rolled, 2), {...rolled, classes: [initialClass, initialClass], hpRolls: {2: 3}});
});

test('withdrawing a reference removes linked row content and preserves independent edits', () => {
  const visible = {packId: 'pubblico', packVersion: '1.0.0', entryId: 'carro', revision: 1};
  const hidden = {...visible, entryId: 'segreto'};
  const transcription = {
    references: [visible, hidden],
    items: [{name: 'Cambio di equipaggiamento'}, {name: 'Carro', reference: visible}, {name: 'Dono segreto', reference: hidden}],
    effects: [{name: 'Effetto segreto', reference: hidden}],
    hitPoints: {current: 1, maximum: 12, temporary: 0},
  };
  const next = pruneTranscription(transcription, ref => ref === visible);
  assert.deepEqual(next.references, [visible]);
  assert.deepEqual(next.items.map(item => item.name), ['Cambio di equipaggiamento', 'Carro']);
  assert.deepEqual(next.effects, []);
  assert.deepEqual(next.hitPoints, transcription.hitPoints);
});

test('legacy equipment routes missing and invalid nested choices to equipment', () => {
  const kit = {id: 'background.demo/background/starting-equipment-2', step: 'options', equipment: true, min: 1};
  const tool = {id: kit.id + '/a/tool', parentChoiceId: kit.id, step: 'options', min: 1};
  const issue = {code: 'invalid_choice', path: tool.id + '/old', message: 'Oggetto indisponibile.'};
  const evaluation = {choices: [kit, tool], retainedChoices: {[kit.id]: ['a']}, issues: [issue]};
  assert.deepEqual(wizardIssues(evaluation).get('equipment'), [issue]);
  assert.equal(resolveWizardStep({...remote(4), build, evaluation}), 'equipment');
});
