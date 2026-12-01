import type { BuildInput, Diagnostic, Draft, DraftChanges, DraftMode, EntryRef, Evaluation } from './api';
import type { WizardStep } from './step-types';
import type { Transcription } from './transcription';

export type DraftBuffer = DraftChanges & {draftId: string; dirty: boolean; mechanicsDirty: boolean};
export type BuilderView = {type: 'draft' | 'sheet'; id: string};
type WizardPosition = {draftId: string; step: WizardStep; savedStep: WizardStep};
export type BuilderSession = {
  view: BuilderView | null;
  buffer: DraftBuffer | null;
  needsReferenceCheck: boolean;
  wizard: WizardPosition | null;
};

export const draftModeLabel: Record<DraftMode, string> = {guided: 'Creazione guidata', transcription: 'Trascrizione'};

export function newBuilderSession(): BuilderSession {
  return {view: null, buffer: null, needsReferenceCheck: false, wizard: null};
}

export const wizardSteps = [
  {id: 'species', label: 'Specie'},
  {id: 'class', label: 'Classe e livello'},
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

const stepByField: Partial<Record<string, WizardStep>> = {
  species: 'species', classes: 'class', background: 'background', abilities: 'abilities',
  choices: 'options', replacements: 'features', hpRolls: 'hp', equipped: 'equipment',
  purchases: 'equipment', armorClass: 'equipment', policy: 'equipment', name: 'profile', profile: 'profile',
};

export function wizardIssues(evaluation: Evaluation | null | undefined) {
  const grouped = new Map<WizardStep, Diagnostic[]>();
  if (!evaluation) return grouped;
  for (const issue of evaluation.issues) {
    const choice = evaluation.choices.find(({id}) => issue.path === id || issue.path.startsWith(`${id}/`));
    const replacement = evaluation.replacements?.find(({id}) => issue.path === id || issue.path.startsWith(`${id}/`));
    const field = issue.path.split('/')[1];
    const step = choice?.step ?? (replacement && (replacement.kind === 'spell' ? 'spells' : 'features'))
      ?? (issue.path.startsWith('/') ? stepByField[field] : undefined) ?? 'profile';
    const current = grouped.get(step) ?? [];
    current.push(issue);
    grouped.set(step, current);
  }
  return grouped;
}

export function resolveWizardStep(draft: Draft): WizardStep {
  if (draft.wizardStep && wizardSteps.some(step => step.id === draft.wizardStep)) return draft.wizardStep;
  const build = draft.build;
  const missing = new Set<WizardStep>();
  if (!build.species) missing.add('species');
  if ((build.classes?.length ?? 0) < draft.targetLevel) missing.add('class');
  if (!build.background) missing.add('background');
  if (!build.abilities) missing.add('abilities');
  const evaluation = draft.evaluation;
  if (evaluation?.originChoicesNeedReview) missing.add('abilities');
  const issues = wizardIssues(evaluation);
  for (const choice of evaluation?.choices ?? []) {
    if ((evaluation?.retainedChoices?.[choice.id]?.length ?? 0) < choice.min) missing.add(choice.step);
  }
  return wizardSteps.find(({id}) => missing.has(id) || issues.has(id))?.id ?? 'profile';
}

export function hasUnsavedWizardStep(wizard: WizardPosition | null): boolean {
  return wizard !== null && wizard.step !== wizard.savedStep;
}

export function wizardOnRefresh(wizard: WizardPosition | null, draft: Draft): WizardPosition | null {
  if (draft.mode !== 'guided') return null;
  const savedStep = resolveWizardStep(draft);
  const step = wizard?.draftId === draft.id && hasUnsavedWizardStep(wizard) ? wizard.step : savedStep;
  return {draftId: draft.id, step, savedStep};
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
