import type { BuildInput, ChoiceView, Diagnostic, Draft, DraftChanges, DraftMode, EntryRef, Evaluation } from './api';
import { sameEntry } from './origin-progression.ts';
import type { WizardStep } from './step-types';
import type { Transcription } from './transcription';

export type DraftBuffer = DraftChanges & {draftId: string; dirty: boolean; mechanicsDirty: boolean};
export type BuilderView =
  | {type: 'opening-guided'; legacyCharacterId?: string}
  | {type: 'draft'; id: string; mode: DraftMode}
  | {type: 'sheet'; id: string};

export function isGuidedBuilder(view: BuilderView | null): boolean {
  return view?.type === 'opening-guided' || (view?.type === 'draft' && view.mode === 'guided');
}
type WizardPosition = {
  draftId: string;
  step: WizardStep;
  savedStep: WizardStep;
  reached: WizardStep[];
  savedReached: WizardStep[];
};
export type BuilderSession = {
  view: BuilderView | null;
  buffer: DraftBuffer | null;
  needsReferenceCheck: boolean;
  wizard: WizardPosition | null;
  provisional: {draftId: string; revision: number; discardToken: string} | null;
};

export const draftModeLabel: Record<DraftMode, string> = {guided: 'Creazione guidata', transcription: 'Trascrizione'};

export function newBuilderSession(): BuilderSession {
  return {view: null, buffer: null, needsReferenceCheck: false, wizard: null, provisional: null};
}

export const wizardSteps = [
  {id: 'species', label: 'Specie'},
  {id: 'lineage', label: 'Lignaggio'},
  {id: 'level', label: 'Livello'},
  {id: 'class', label: 'Classe'},
  {id: 'subclass', label: 'Sottoclasse'},
  {id: 'background', label: 'Background'},
  {id: 'abilities', label: 'Punteggi di caratteristica'},
  {id: 'features', label: 'Privilegi di classe'},
  {id: 'proficiencies', label: 'Competenze e lingue'},
  {id: 'options', label: 'Opzioni'},
  {id: 'hp', label: 'Punti ferita'},
  {id: 'spells', label: 'Incantesimi e trucchetti'},
  {id: 'equipment', label: 'Equipaggiamento e acquisti'},
  {id: 'profile', label: 'Identità e profilo'},
] as const satisfies readonly {id: WizardStep; label: string}[];

function hasLineageStep(evaluation: Evaluation | null | undefined) {
  return evaluation?.choices.some(choice => choice.lineage === true) ?? false;
}

function hasSubclassStep(evaluation: Evaluation | null | undefined) {
  return evaluation?.choices.some(choice => choice.subclass === true) ?? false;
}

function wizardPath(lineage: boolean, subclass: boolean, current?: WizardStep) {
  return wizardSteps.filter(({id}) => id === current || ((id !== 'lineage' || lineage) && (id !== 'subclass' || subclass)));
}

export function visitedWizardSteps(evaluation: Evaluation | null | undefined) {
  return wizardPath(hasLineageStep(evaluation), hasSubclassStep(evaluation));
}

function speciesChoices(choices: BuildInput['choices'] = {}) {
  // The evaluator prefixes nested choice IDs with references before their root scope.
  return Object.entries(choices).filter(([id]) => id.split('/').find(segment => !segment.includes('@')) === 'species');
}

function sameSpeciesChoices(current: BuildInput['choices'] | undefined, evaluated: BuildInput['choices'] | undefined) {
  const confirmed = new Map(speciesChoices(evaluated));
  const selected = speciesChoices(current);
  return selected.length === confirmed.size && selected.every(([id, options]) => {
    const previous = confirmed.get(id);
    return previous?.length === options.length && options.every((option, index) => option === previous[index]);
  });
}

export function wizardNavigation(step: WizardStep, build: BuildInput | undefined,
  evaluation: Evaluation | null, evaluatedBuild: BuildInput | null, choicesPending = false) {
  // An older preview can still confirm a branch if its inputs match the working draft.
  const lineageConfirmed = evaluation && evaluatedBuild && sameEntry(build?.species, evaluatedBuild.species)
    && sameSpeciesChoices(build?.choices, evaluatedBuild.choices);
  const classes = build?.classes ?? [];
  const evaluatedClasses = evaluatedBuild?.classes ?? [];
  const subclassConfirmed = evaluation && classes.length === evaluatedClasses.length
    && classes.every((reference, index) => sameEntry(reference, evaluatedClasses[index]));
  const knownLineage = hasLineageStep(evaluation);
  const knownSubclass = hasSubclassStep(evaluation);
  // During a preview, changed prerequisites can open a previously absent step.
  const lineage = !build?.species ? false : lineageConfirmed && (!choicesPending || knownLineage) ? knownLineage : null;
  const subclass = !classes.length ? false : subclassConfirmed && (!choicesPending || knownSubclass) ? knownSubclass : null;
  const steps = wizardPath(lineage ?? knownLineage, subclass ?? knownSubclass, step);
  const index = steps.findIndex(item => item.id === step);
  const fallback: WizardStep | undefined = step === 'lineage' && lineage === false ? 'species'
    : step === 'subclass' && subclass === false ? 'class' : undefined;
  const waiting = (step === 'species' || step === 'lineage') && lineage === null
    || (step === 'class' || step === 'subclass') && subclass === null;
  return {
    steps, phase: index + 1, current: steps[index], previous: index > 0 ? steps[index - 1] : undefined,
    next: steps.at(index + 1), fallback, waiting, conditional: {lineage, subclass},
  };
}

export function isLegacyKitPath(path: string) {
  return /(?:^|\/)starting-equipment(?:-\d+)?(?:\/|$)/.test(path);
}

export function equipmentChoice(choice: ChoiceView, choices: readonly ChoiceView[]): boolean {
  if (choice.step === 'equipment' || choice.equipment || isLegacyKitPath(choice.id)) return true;
  return choices.some(parent => (parent.step === 'equipment' || parent.equipment)
    && (choice.parentChoiceId === parent.id || choice.id.startsWith(`${parent.id}/`) || choice.id.includes(`/${parent.id}/`)));
}

function stepForChoice(choice: ChoiceView, choices: readonly ChoiceView[]): WizardStep {
  return equipmentChoice(choice, choices) ? 'equipment' : choice.lineage ? 'lineage' : choice.subclass ? 'subclass' : choice.step;
}

const stepByField: Partial<Record<string, WizardStep>> = {
  species: 'species', classes: 'class', targetLevel: 'level', background: 'background', abilities: 'abilities',
  choices: 'options', replacements: 'features', hpRolls: 'hp', equipped: 'equipment',
  purchases: 'equipment', equipment: 'equipment', armorClass: 'equipment', policy: 'equipment', name: 'profile', profile: 'profile',
};

export function wizardIssues(evaluation: Evaluation | null | undefined) {
  const grouped = new Map<WizardStep, Diagnostic[]>();
  if (!evaluation) return grouped;
  for (const issue of evaluation.issues) {
    const path = issue.path.replace(/^\//, '');
    const matches = ({id}: {id: string}) => {
      const key = id.replace(/^\//, '');
      return path === key || path.startsWith(`${key}/`);
    };
    let choice: ChoiceView | undefined;
    for (const candidate of evaluation.choices) {
      if (matches(candidate) && (!choice || candidate.id.length > choice.id.length)) choice = candidate;
    }
    const replacement = evaluation.replacements?.find(matches);
    const field = path.split('/')[0];
    const step = (choice && stepForChoice(choice, evaluation.choices)) ?? (replacement && (replacement.kind === 'spell' ? 'spells' : 'features'))
      ?? (isLegacyKitPath(path) ? 'equipment' : stepByField[field]) ?? 'profile';
    const current = grouped.get(step) ?? [];
    current.push(issue);
    grouped.set(step, current);
  }
  return grouped;
}

function wizardNeedsReview(build: BuildInput, targetLevel: number, evaluation: Evaluation | null | undefined) {
  const missing = new Set(wizardIssues(evaluation).keys());
  if (!build.species) missing.add('species');
  if ((build.classes?.length ?? 0) !== targetLevel) missing.add('class');
  if (!build.background) missing.add('background');
  if (!build.abilities || evaluation?.originChoicesNeedReview) missing.add('abilities');
  const choices = evaluation?.choices ?? [];
  for (const choice of choices) {
    if ((evaluation?.retainedChoices?.[choice.id]?.length ?? 0) < choice.min) missing.add(stepForChoice(choice, choices));
  }
  return missing;
}

export function resolveWizardStep(draft: Draft): WizardStep {
  if (draft.wizardStep && wizardSteps.some(step => step.id === draft.wizardStep)) return draft.wizardStep;
  const missing = wizardNeedsReview(draft.build, draft.targetLevel, draft.evaluation);
  return visitedWizardSteps(draft.evaluation).find(({id}) => missing.has(id))?.id ?? 'profile';
}

type WizardStepStatus = 'current' | 'complete' | 'review' | 'future';

export function wizardProgress(navigation: ReturnType<typeof wizardNavigation>, reached: readonly WizardStep[],
  build: BuildInput, targetLevel: number, evaluation: Evaluation | null, pending: boolean, localProfileError = false) {
  const review = wizardNeedsReview(build, targetLevel, evaluation);
  if (localProfileError) review.add('profile');
  let blocked = false;
  let completed = 0;
  const steps = navigation.steps.map((item, index) => {
    const {id} = item;
    const current = id === navigation.current.id;
    const visited = current || reached.includes(id);
    const available = id !== 'lineage' && id !== 'subclass' || navigation.conditional[id] === true;
    const verified = !!evaluation && available && !review.has(id);
    const canJump = !current && visited && available && !blocked && (!pending || index < navigation.phase - 1);
    // A shortcut may end at the first step to repair, but cannot skip that step.
    blocked ||= !visited || !available || review.has(id);
    if (visited && verified) completed += 1;
    const status: WizardStepStatus = current ? 'current' : !visited ? 'future' : verified ? 'complete' : 'review';
    return {...item, status, canJump};
  });
  return {steps, completed};
}

function orderedWizardSteps(steps: readonly WizardStep[]) {
  return wizardSteps.filter(({id}) => steps.includes(id)).map(({id}) => id);
}

export function visitWizardStep(wizard: WizardPosition, step: WizardStep): WizardPosition {
  const reached = wizard.reached.includes(step) ? wizard.reached : orderedWizardSteps([...wizard.reached, step]);
  return {...wizard, step, reached};
}

export function forgetWizardStep(wizard: WizardPosition, step: 'lineage' | 'subclass'): WizardPosition {
  if (!wizard.reached.includes(step)) return wizard;
  return {...wizard, reached: wizard.reached.filter(id => id !== step)};
}

export function wizardOnBuildChange(wizard: WizardPosition, before: BuildInput, after: BuildInput): WizardPosition {
  if (wizard.step !== 'lineage' && (before.species || after.species) && !sameEntry(before.species, after.species)) {
    wizard = forgetWizardStep(wizard, 'lineage');
  }
  if (wizard.step !== 'subclass' && (before.classes.length !== after.classes.length
    || before.classes.some((entry, index) => !sameEntry(entry, after.classes[index])))) {
    wizard = forgetWizardStep(wizard, 'subclass');
  }
  return wizard;
}

export function hasUnsavedWizardStep(wizard: WizardPosition | null): boolean {
  return wizard !== null && (wizard.step !== wizard.savedStep || wizard.reached.length !== wizard.savedReached.length
    || wizard.reached.some((step, index) => step !== wizard.savedReached[index]));
}

export function wizardOnRefresh(wizard: WizardPosition | null, draft: Draft): WizardPosition | null {
  if (draft.mode !== 'guided') return null;
  const savedStep = resolveWizardStep(draft);
  const path = wizardPath(hasLineageStep(draft.evaluation), hasSubclassStep(draft.evaluation), savedStep);
  const legacyReached = path.slice(0, path.findIndex(({id}) => id === savedStep) + 1).map(({id}) => id);
  const savedReached = draft.wizardReached
    ? orderedWizardSteps([...draft.wizardReached, savedStep])
    : legacyReached;
  const draftId = draft.id;
  if (wizard?.draftId === draftId && hasUnsavedWizardStep(wizard)) return {...wizard, savedStep, savedReached};
  return {draftId, step: savedStep, reached: savedReached, savedStep, savedReached};
}

export function unretainedChoices(build: BuildInput, evaluation: Evaluation) {
  const labels = new Map(evaluation.choices.map(({id, label}) => [id, label]));
  return Object.entries(build.choices).flatMap(([id, selected]) => {
    const retained = evaluation.retainedChoices[id] ?? [];
    if (retained.length === selected.length && selected.every(option => retained.includes(option))) return [];
    const label = labels.get(id);
    return [label ? {id, label} : {id}];
  });
}

export function trimBuildLevels(build: BuildInput, targetLevel: number): BuildInput {
  const hpRolls = build.hpRolls && Object.fromEntries(
    Object.entries(build.hpRolls).filter(([level]) => Number(level) <= targetLevel),
  );
  return {...build, classes: build.classes.slice(0, targetLevel), hpRolls};
}

export function draftBuffer(draft: Draft): DraftBuffer {
  return {
    draftId: draft.id,
    revision: draft.revision,
    name: draft.name,
    build: {...draft.build, classes: draft.build.classes ?? [], choices: draft.build.choices ?? {}},
    targetLevel: draft.targetLevel,
    multiclass: draft.multiclass ?? undefined,
    transcription: draft.transcription,
    policy: draft.policy,
    dirty: false,
    mechanicsDirty: false,
  };
}

export function draftOnRefresh(buffer: DraftBuffer | null, draft: Draft) {
  if (buffer?.draftId === draft.id && buffer.dirty) {
    return {buffer, conflicted: buffer.revision !== draft.revision};
  }
  return {buffer: draftBuffer(draft), conflicted: false};
}

export function transcriptionReferences(transcription: Transcription) {
  const refs = transcription.references.slice();
  for (const {reference} of [...transcription.items, ...transcription.effects]) {
    if (reference) refs.push(reference);
  }
  return refs;
}

export function pruneTranscription(transcription: Transcription, isVisible: (ref: EntryRef) => boolean): Transcription {
  return {
    ...transcription,
    references: transcription.references.filter(isVisible),
    items: transcription.items.filter(item => !item.reference || isVisible(item.reference)),
    effects: transcription.effects.filter(effect => !effect.reference || isVisible(effect.reference)),
  };
}
